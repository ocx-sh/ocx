# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The means that the OCX version selection tests stand on."""

from __future__ import annotations

import concurrent.futures
import functools
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
from collections.abc import Iterator
from pathlib import Path
from types import SimpleNamespace

import pytest

from src import launcher_fixtures, previous_release
from src.helpers import walk_dirs_no_links
from src.runner import OcxRunner, current_platform
from src.toolchain_fixtures import read_link
from src.use_version import (
    MATRIX,
    SECOND_VERSION,
    SecondBuild,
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
    wait_gone,
    write_project,
    write_record,
    write_stand_in,
    write_starter,
)

pytestmark = pytest.mark.command("version")


@pytest.mark.requires_testing_build
def test_two_builds_differ(
    ocx: OcxRunner, ocx_home: Path, tmp_path: Path, second_build: SecondBuild
) -> None:
    newer = OcxRunner(second_build.program, ocx_home, ocx.registry)

    assert newer.json("--offline", "version")["version"] == SECOND_VERSION
    assert ocx.json("--offline", "version")["version"] != SECOND_VERSION

    # What only the second build accepts: arguments, what it prints, and how the first one refuses it.
    refusals = [
        (
            ["successor", "--any", "word"],
            "successor\n--any\nword\n",
            "unknown subcommand 'successor'",
        ),
        (["run", "-x", "word"], "run\n-x\nword\n", "'run' was removed in 0.7.0"),
        (
            ["--successor-switch", "successor"],
            "successor\n",
            "unexpected argument '--successor-switch'",
        ),
        (
            ["--successor-value=x", "successor"],
            "successor\n",
            "unexpected argument '--successor-value'",
        ),
        (["index", "catalog", "--tags"], None, "--tags was removed in 0.7.0"),
    ]
    for args, printed, refusal in refusals:
        accepted = newer.run("--offline", *args, format=None)
        assert printed is None or accepted.stdout == printed, args
        refused = ocx.run("--offline", *args, format=None, check=False)
        assert refused.returncode == 64, (args, refused.stderr)
        assert refusal in refused.stderr, args

    # A spelling the first build renamed still works there, with a warning; the second build just has it.
    warning = "warning: --verify is deprecated"
    login = [
        "login",
        "--verify",
        "--username",
        "u",
        "--password-stdin",
        "--allow-insecure-store",
        ocx.registry,
    ]
    env = {"DOCKER_CONFIG": str(tmp_path / "docker")}
    assert (
        warning
        not in newer.run(*login, format=None, env_overrides=env, stdin="p").stderr
    )
    assert warning in ocx.run(*login, format=None, env_overrides=env, stdin="p").stderr

    exported = subprocess.run(
        [str(second_build.schema), "cli"],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=30,
        check=True,
    )
    document = json.loads(exported.stdout)
    root = document["root"]
    commands = {tuple(command["path"]): command for command in _commands(root)}
    assert ("successor",) in commands
    assert ("run",) in commands
    assert {"successor-switch", "successor-value"} <= _flags(root)
    assert "tags" in _flags(commands["index", "catalog"])
    verify = next(arg for arg in commands["login",]["args"] if arg["long"] == "verify")
    assert verify.get("deprecated") is None


@pytest.mark.requires_testing_build
def test_each_start_of_ocx_is_one_line(ocx: OcxRunner, tmp_path: Path) -> None:
    log = StartLog(tmp_path / "starts")
    env = {**ocx.env, **log.env}
    version = ocx.json("--offline", "version")["version"]

    for _ in range(2):
        assert run_limited([ocx.binary, "--offline", "about"], env=env).returncode == 0

    first, second = log.starts()
    assert first.pid != second.pid
    for start in (first, second):
        assert start.words == ("--offline", "about")
        assert start.version == version
        assert start.program == ocx.binary.resolve()
        assert (start.marker, start.state) == ("", None)
    assert log.queries() == []


@pytest.mark.requires_testing_build
def test_version_queries_are_counted_apart(ocx: OcxRunner, tmp_path: Path) -> None:
    log = StartLog(tmp_path / "starts")
    query = "1 0.9.1 installed - /a path/with spaces/ocx"
    locked = "1 0.9.1 locked sha256:0 /ocx"
    for marker, words in [
        (query, ["version"]),
        (query, ["--format", "json", "version"]),
        (query, ["about"]),
        (locked, ["version"]),
        ("", ["version"]),
    ]:
        env = {**ocx.env, **log.env, "__OCX_HANDOVER": marker}
        assert run_limited([ocx.binary, *words], env=env).returncode == 0

    assert [line.words for line in log.queries()] == [
        ("version",),
        ("--format", "json", "version"),
    ]
    assert [(line.words, line.state) for line in log.starts()] == [
        (("about",), "installed"),
        (("version",), "locked"),
        (("version",), None),
    ]
    assert log.queries()[0].marker == query


@pytest.mark.requires_testing_build
def test_starts_at_the_same_time_give_whole_lines(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    log = StartLog(tmp_path / "starts")
    env = {**ocx.env, **log.env}
    # Long and unlike each other, so two lines written into each other would not read back.
    words = [f"{number:02}" * 400 for number in range(20)]

    with concurrent.futures.ThreadPoolExecutor(len(words)) as pool:
        list(
            pool.map(
                lambda word: run_limited([ocx.binary, "about", word], env=env), words
            )
        )

    starts = log.starts()
    assert sorted(start.words[1] for start in starts) == words
    assert len({start.pid for start in starts}) == len(words)


@pytest.mark.requires_testing_build
def test_a_starter_writes_the_line_for_a_program_that_cannot(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    log = StartLog(tmp_path / "starts")
    env = {**ocx.env, **log.env, "__OCX_HANDOVER": "1 0.9.1 locked - /elsewhere"}
    starter = write_starter(tmp_path / "bin", ocx.binary, version="0.6.8", log=log)

    result = run_limited([starter, "--offline", "about", "two\nlines"], env=env)

    assert result.returncode == 64, result.stderr
    # The starter's line comes first, then the one of the build it became.
    line, own = log.lines()
    assert (line.version, line.program) == ("0.6.8", starter.resolve())
    # Windows has no `exec`: there the starter waits for a process of its own.
    assert (line.pid == own.pid) == (sys.platform != "win32")
    assert (line.marker, line.words) == (
        own.marker,
        ("--offline", "about", "two lines"),
    )
    assert own.program == ocx.binary.resolve()


def test_a_process_at_its_limit_fails_the_test_and_leaves_no_process(
    tmp_path: Path,
) -> None:
    pids = tmp_path / "pids"
    # The child lets go of the pipes, so only ending the whole group ends it.
    hang = (
        "import os, pathlib, subprocess, sys, time;"
        "child = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'],"
        " stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL);"
        "pathlib.Path(sys.argv[1]).write_text(f'{os.getpid()} {child.pid}');"
        "time.sleep(60)"
    )

    with pytest.raises(pytest.fail.Exception, match="ran longer than 5 s") as failure:
        run_limited([sys.executable, "-c", hang, pids], env=dict(os.environ), limit=5)

    assert str(pids) in str(failure.value)
    for pid in map(int, pids.read_text(encoding="utf-8").split()):
        assert wait_gone(pid), pid


def test_a_start_through_the_runner_has_a_limit(
    ocx_home: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    runner = OcxRunner(Path(sys.executable), ocx_home, "localhost:1")
    written = "import sys; sys.stdout.buffer.write(b'one\\r\\ntwo\\n')"
    assert runner.plain("-c", written).stdout == "one\ntwo\n"

    short = functools.partial(OcxRunner.limited, limit=2)
    monkeypatch.setattr(OcxRunner, "limited", staticmethod(short))
    with pytest.raises(pytest.fail.Exception, match=r"ran longer than 2 s.*time\.sleep"):
        runner.plain("-c", "import time; time.sleep(60)")


def test_only_one_native_program_is_compiled_at_a_time(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The first compile may install a toolchain, and a second install beside it breaks both."""
    installing = threading.Lock()

    def rustc(command: list[str], **_: object) -> subprocess.CompletedProcess[str]:
        if not installing.acquire(blocking=False):
            return subprocess.CompletedProcess(command, 1, "", "another install is running")
        time.sleep(1)
        Path(command[command.index("-o") + 1]).write_text("compiled", encoding="utf-8")
        installing.release()
        return subprocess.CompletedProcess(command, 0, "", "")

    monkeypatch.setattr(tempfile, "tempdir", str(tmp_path))
    monkeypatch.setattr(shutil, "which", lambda name: name)
    monkeypatch.setattr(
        launcher_fixtures, "subprocess", SimpleNamespace(run=rustc, DEVNULL=subprocess.DEVNULL)
    )
    with concurrent.futures.ThreadPoolExecutor() as pool:
        names, sources = ("starter", "recorder"), ("fn a", "fn b")
        compiled = list(pool.map(launcher_fixtures.compile_native, names, sources))
    assert [program.name for program in compiled] == ["starter.exe", "recorder.exe"]


_QUERY = ["--format", "json", "version"]
_MARKER = "1 0.9.1 installed - /opt/a path/ocx"
# What a shell or a text reading would change: empty, quoted, spread over lines, looking like options.
_ODD = [
    "",
    "a \"quote\" and 'another'",
    "two\nlines\r\nand\ttabs",
    " spaced out ",
    "--",
    "-x=$HOME *",
]


def _environment(**extra: str) -> dict[str, str]:
    """A small environment of its own on POSIX; Windows programs need the system's to start."""
    base = dict(os.environ) if sys.platform == "win32" else {"PATH": os.environ["PATH"]}
    return {**base, "ODD_VALUE": 'quote " and\nline', "EMPTY_VALUE": "", **extra}


def _passed_on(env: dict[str, str]) -> dict[str, str]:
    """Without the variable that Windows sets per process: an emulated x64 Python has `AMD64`, its arm64 child `ARM64`."""
    return {key: value for key, value in env.items() if key != "PROCESSOR_ARCHITECTURE"}


def test_a_stand_in_records_what_arrives_byte_for_byte(tmp_path: Path) -> None:
    exe, log = write_stand_in(tmp_path / "stand in", version="9.9.9", exit_code=7)
    cwd = tmp_path / "from here"
    cwd.mkdir()
    # Bytes that are not UTF-8 exist on POSIX only; a Windows string cannot carry them.
    raw = [] if sys.platform == "win32" else [os.fsdecode(b"not \xff\xfe text")]
    args = [*_ODD, *raw]
    env = _environment(**({"RAW_VALUE": raw[0]} if raw else {}))
    stdin = b"first line\nsecond \x00 \xff without an end"

    result = run_limited([exe, *args], env=env, cwd=cwd, stdin=stdin)

    assert (result.returncode, result.stdout, result.stderr) == (7, "", "")
    (call,) = recorded(log)
    assert call["argv"] == args
    assert _passed_on(call["env"]) == _passed_on(env)
    assert Path(call["cwd"]) == cwd.resolve()
    assert call["stdin"].encode("utf-8", "surrogateescape") == stdin
    if raw:
        line = log.read_text(encoding="utf-8")
        assert line.count(b"not \xff\xfe text".hex()) == 2, line


def test_a_stand_in_answers_the_version_query(tmp_path: Path) -> None:
    exe, log = write_stand_in(tmp_path / "answers", version="9.9.9", exit_code=7)
    silent, silent_log = write_stand_in(tmp_path / "silent", version=None, exit_code=7)
    env = _environment(__OCX_HANDOVER=_MARKER)

    document = run_limited([exe, *_QUERY], env=env, stdin="not for a query")
    text = run_limited([exe, "version"], env=env)
    other = run_limited([exe, "about"], env=env)
    unanswered = run_limited([silent, *_QUERY], env=env)

    assert (document.returncode, json.loads(document.stdout)["version"]) == (0, "9.9.9")
    assert (text.returncode, text.stdout.splitlines()) == (0, ["9.9.9"])
    assert (other.returncode, other.stdout) == (7, "")
    assert (unanswered.returncode, unanswered.stdout) == (7, "")
    assert [call["argv"] for call in recorded(log)] == [["about"]]
    assert [(call["argv"], call["stdin"]) for call in recorded(log, queries=True)] == [
        (_QUERY, None),
        (["version"], None),
        (["about"], ""),
    ]
    assert len(recorded(silent_log, queries=True)) == 1


def test_the_marker_remover_calls_the_installed_ocx(tmp_path: Path) -> None:
    installed, installed_log = write_stand_in(
        tmp_path / "installed", version=None, exit_code=5
    )
    remover, log = write_stand_in(
        tmp_path / "remover", version="9.9.9", installed=installed
    )
    env = _environment(__OCX_HANDOVER=_MARKER, OCX_GLOBAL="1")

    query = run_limited([remover, *_QUERY], env=env)
    result = run_limited([remover, *_ODD], env=env, stdin="for the installed one")

    assert (query.returncode, json.loads(query.stdout)["version"]) == (0, "9.9.9")
    assert result.returncode == 5, result.stderr
    (own,) = recorded(log)
    assert (own["argv"], _passed_on(own["env"])) == (_ODD, _passed_on(env))
    (call,) = recorded(installed_log, queries=True)
    assert call["argv"] == _ODD
    assert _passed_on(call["env"]) == {
        key: value for key, value in _passed_on(env).items() if key != "__OCX_HANDOVER"
    }
    assert call["stdin"] == "for the installed one"


def _commands(command: dict) -> Iterator[dict]:
    for child in command["commands"]:
        yield child
        yield from _commands(child)


def _flags(command: dict) -> set[str]:
    return {arg["long"] for arg in command["args"] if arg.get("long")}


# ---------------------------------------------------------------------------
# Published versions, hand-written projects, starting points
# ---------------------------------------------------------------------------


_UPDATE_AVAILABLE = 88


def _says(program: Path, env: dict[str, str], cwd: Path, *args: str) -> str:
    result = run_limited([program, *args], env=env, cwd=cwd)
    assert result.returncode == 0, result.stderr
    return result.stdout


@pytest.mark.requires_testing_build
@pytest.mark.parametrize("indexed", [True, False], ids=["static index", "registry only"])
def test_published_builds_install_by_tag_and_by_digest(
    ocx: OcxRunner, tmp_path: Path, second_build: SecondBuild, indexed: bool
) -> None:
    own = ocx.json("--offline", "version")["version"]

    with ocx_image(ocx, tmp_path / "image", indexed=indexed) as image:
        first = image.publish(own, program_files(ocx.binary))
        second = image.publish(SECOND_VERSION, program_files(second_build.program))
        image.apply(ocx)

        for published, version in [(first, own), (second, SECOND_VERSION)]:
            for reference in (image.ref(published.tag), image.ref(published.digest)):
                program = install_version(ocx, reference)
                said = _says(program, ocx.env, tmp_path, "--offline", "version")
                assert said.strip() == version, reference

        # What OCX takes for itself is this image: the check names its newest tag.
        install_version(ocx, image.ref(first.tag), select=True)
        check = ocx.run("self", "update", "--check", check=False)
        assert check.returncode == _UPDATE_AVAILABLE, check.stderr
        assert SECOND_VERSION in check.stdout, check.stdout
        if image.server is not None:
            assert f"/p/{image.repository}.json" in image.server.paths()


@pytest.mark.requires_testing_build
def test_a_number_can_have_two_digests_and_a_tag_can_move(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    program, _ = write_stand_in(tmp_path / "program", version="0.9.1")

    with ocx_image(ocx, tmp_path / "image") as image:
        first = image.publish("0.9.1", program_files(program), also=["0.9"])
        second = image.publish("0.9.1_2", program_files(program))
        image.apply(ocx)
        assert first.digest != second.digest
        assert first.leaf != second.leaf

        before = install_version(ocx, image.ref("0.9"))
        image.move("0.9", second)
        ocx.plain("index", "update", image.ref("0.9"))
        after = install_version(ocx, image.ref("0.9"))

        assert before == install_version(ocx, image.ref(first.digest))
        assert after == install_version(ocx, image.ref(second.digest))


@pytest.mark.requires_testing_build
def test_installed_programs_can_be_broken_one_at_a_time(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    program, _ = write_stand_in(tmp_path / "program", version="0.9.1")

    with ocx_image(ocx, tmp_path / "image", indexed=False) as image:
        image.apply(ocx)
        found = {}
        for how in ("missing", "damaged", "not_executable"):
            published = image.publish(how, program_files(program))
            installed = install_version(ocx, image.ref(published.digest))
            break_program(installed, how)
            found[how] = installed

    assert not found["missing"].exists()
    assert found["damaged"].read_bytes().startswith(b"#!/nonexistent")
    assert found["not_executable"].read_bytes() == program.read_bytes()
    with pytest.raises(PermissionError):
        run_limited([found["not_executable"]], env=ocx.env)


@pytest.mark.requires_testing_build
def test_the_previous_release_reports_a_number_its_tag_does_not(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    previous = previous_release.resolve()
    tag = previous_release.pinned_tag()
    log = StartLog(tmp_path / "starts")

    said = _says(previous, ocx.env, tmp_path, "--offline", "version").strip()
    # The number a release reports is its tag without the build timestamp.
    assert tag != said
    assert tag.startswith(f"{said}_"), (tag, said)

    with ocx_image(ocx, tmp_path / "image") as image:
        files = behind_starter(tmp_path / "starter", previous, version=said, log=log)
        published = image.publish(tag, files)
        image.apply(ocx)
        installed = install_version(ocx, image.ref(published.digest))

        again = _says(installed, {**ocx.env, **log.env}, tmp_path, "--offline", "version")

    assert again.strip() == said
    (start,) = log.lines()
    assert (start.version, start.program) == (said, installed.resolve())
    assert start.words == ("--offline", "version")


def test_a_project_is_written_with_the_key_and_the_table_by_hand(
    ocx: OcxRunner, tmp_path: Path, published_package
) -> None:
    digest = "sha256:" + "a" * 64
    table = self_table("0.8", "0.8.3", digest, extra="later = 1\n")

    path = write_project(
        ocx,
        tmp_path / "project",
        use_version="0.8",
        lock_self=table,
        body=f'[tools]\nhello = "{published_package.fq}"\n',
    )
    bare = write_project(ocx, tmp_path / "bare", lock_self=table)

    assert tomllib.loads(path.read_text(encoding="utf-8"))["use-version"] == "0.8"
    text = path.with_name("ocx.lock").read_text(encoding="utf-8")
    assert text.index("[metadata]") < text.index("[self]") < text.index("[[tool]]")
    lock = tomllib.loads(text)
    assert lock["self"] == {"declared": "0.8", "version": "0.8.3", "digest": digest, "later": 1}
    assert [tool["name"] for tool in lock["tool"]] == ["hello"]
    assert tomllib.loads(bare.with_name("ocx.lock").read_text(encoding="utf-8"))["self"]["digest"] == digest

    record = write_record(Path(ocx.env["OCX_HOME"]), digest, digest, "0.8.3")
    platform = current_platform().replace("/", "-")
    assert record.relative_to(ocx.env["OCX_HOME"]).as_posix() == f"state/ocx/sha256-{'a' * 64}.{platform}.json"
    assert json.loads(record.read_text(encoding="utf-8")) == {"v": 1, "leaf": digest, "version": "0.8.3"}


@pytest.mark.requires_testing_build
def test_the_starting_points_are_copies_of_one_prepared_home(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    builds = {}
    for name, version in [("A", "0.8.3"), ("B", "0.9.1")]:
        program, _ = write_stand_in(tmp_path / name, version=version, log=tmp_path / f"{name}.log")
        builds[name] = (version, program_files(program), version)
    assert len(MATRIX) == len(set(map(str, MATRIX))) == 4 * 5 * 3 * 2 == 120

    with ocx_image(ocx, tmp_path / "image") as image:
        points = prepare_starting_points(tmp_path / "template", ocx, image, builds)
        wanted = [
            case
            for case in MATRIX
            if (case.flag, case.variable, case.project) in [(None, None, None), ("B", "", "A"), ("none", "none", "B")]
        ]
        made = [(case, points.case(case, tmp_path / f"case-{number}")) for number, case in enumerate(wanted)]

        for case, point in made:
            assert point.args == ([] if case.flag is None else ["--use-version", {"B": "0.9.1", "none": "none"}[case.flag]])
            assert point.env.get("OCX_USE_VERSION") == {None: None, "": "", "none": "none"}[case.variable]
            said = _says(point.program, point.env, point.cwd, "version").strip()
            assert said == {"A": "0.8.3", "B": "0.9.1"}[case.installed], case
            assert point.program.resolve().is_relative_to(point.home.resolve())
            assert (point.cwd / "ocx.toml").exists() == (case.project is not None)
            for link in _links(point.home):
                # Read, not followed: Windows cannot follow a junction to a file, which a link to a blob is.
                aimed = Path(os.path.normpath(link.parent / read_link(link)))
                own = point.home.parent
                assert aimed.is_relative_to(own) or aimed.is_relative_to(own.resolve()), link

        broken, other = made[0][1], made[1][1]
        break_program(broken.program, "damaged")
        assert other.program.read_bytes() != broken.program.read_bytes()
        untouched = points.case(made[0][0], tmp_path / "after")
        assert untouched.program.read_bytes() != broken.program.read_bytes()


def _links(root: Path) -> Iterator[Path]:
    for directory in walk_dirs_no_links(root):
        for entry in os.scandir(directory):
            if entry.is_symlink() or entry.is_junction():
                yield Path(entry.path)
