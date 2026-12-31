# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""What a started version receives: arguments, directory, environment, streams, terminal and signals.

The installed OCX is the build under test, outside the store, so it names itself as installed. The
started versions are stand-ins published as ``ocx.sh/ocx/cli`` that record what reached them.
"""

from __future__ import annotations

import contextlib
import dataclasses
import json
import os
import signal
import subprocess
import sys
import time
from collections.abc import Iterator
from pathlib import Path

import pytest

from src.launcher_fixtures import compile_native, python_script
from src.runner import OcxRunner
from src.shell_matrix import pty_session
from src.use_version import (
    OcxImage,
    Published,
    install_version,
    limited,
    ocx_image,
    program_files,
    recorded,
    run_limited,
    self_table,
    wait_gone,
    write_project,
    write_stand_in,
)

pytestmark = [pytest.mark.command("version"), pytest.mark.requires_testing_build]

LOCKED, DECOY, NAMED, PROBE = "0.8.3", "0.8.5", "0.9.1", "0.9.2"
"""The version a project locks, one that must not start, one a call names, and the probe."""

_WINDOWS = sys.platform == "win32"

_FIXTURE = (
    Path(__file__).resolve().parents[2] / "crates/ocx_cli/tests/frozen/arguments.json"
)
_UNKNOWN_OPTIONS = [
    case
    for case in json.loads(_FIXTURE.read_text(encoding="utf-8"))["cases"]
    if case["set"] == "unknown_option"
]

# Reports its process and terminal, and can wait for an interrupt or a termination.
_PROBE_PY = """\
import json, os, signal, sys, time

argv = sys.argv[1:]
if argv in (["--format", "json", "version"], ["version"]):
    print(VERSION if argv == ["version"] else json.dumps({"schema_version": 2, "version": VERSION}))
    sys.exit(0)
report = os.environ.get("PROBE_REPORT")
if not report:
    sys.exit(0)
got = []
for number in (signal.SIGINT, signal.SIGTERM):
    signal.signal(number, lambda number, frame: got.append(signal.Signals(number).name))


def say():
    state = {"argv": argv, "pid": os.getpid(), "tty": [os.isatty(fd) for fd in (0, 1, 2)], "tool": None}
    state["signal"] = got[0] if got else None
    with open(report + ".new", "w") as out:
        json.dump(state, out)
    os.replace(report + ".new", report)


say()
if argv == ["wait"]:
    deadline = time.monotonic() + 20
    while not got and time.monotonic() < deadline:
        time.sleep(0.02)
    say()
    sys.exit({"SIGINT": 42, "SIGTERM": 43}[got[0]] if got else 9)
"""

# The Windows form: Ctrl-Break instead of signals, and on "tree" a tool of its own.
_PROBE_RS = r"""
use std::io::IsTerminal;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
static BROKEN: AtomicBool = AtomicBool::new(false);
extern "system" fn handle(event: u32) -> i32 {
    if event != 1 { return 0; }
    BROKEN.store(true, Ordering::SeqCst);
    1
}
#[link(name = "kernel32")]
extern "system" { fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32; }
fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv == ["version"] { println!("VERSION_VALUE"); return; }
    if argv == ["--format", "json", "version"] {
        println!("{{\"schema_version\": 2, \"version\": \"VERSION_VALUE\"}}");
        return;
    }
    if argv == ["tool"] { std::thread::sleep(Duration::from_secs(25)); return; }
    let Some(report) = std::env::var_os("PROBE_REPORT") else { return };
    unsafe { SetConsoleCtrlHandler(handle, 1) };
    let tool = (argv == ["tree"]).then(|| {
        let me = std::env::current_exe().expect("own path");
        std::process::Command::new(me).arg("tool").spawn().expect("start the tool").id()
    });
    let say = || {
        let line = format!(
            "{{\"argv\":{argv:?},\"pid\":{},\"tty\":[{},{},{}],\"tool\":{},\"signal\":{}}}",
            std::process::id(),
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
            std::io::stderr().is_terminal(),
            tool.map_or("null".into(), |pid| pid.to_string()),
            if BROKEN.load(Ordering::SeqCst) { "\"CTRL_BREAK\"" } else { "null" },
        );
        let new = std::path::PathBuf::from(&report).with_extension("new");
        std::fs::write(&new, line).expect("write the report");
        std::fs::rename(&new, &report).expect("publish the report");
    };
    say();
    if argv == ["wait"] || argv == ["tree"] {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !BROKEN.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        say();
        std::process::exit(if BROKEN.load(Ordering::SeqCst) { 42 } else { 9 });
    }
}
"""


@dataclasses.dataclass(frozen=True)
class Versions:
    image: OcxImage
    published: dict[str, Published]
    logs: dict[str, Path]
    """Of each stand-in; the probe has none."""


@pytest.fixture(scope="module")
def versions(
    ocx_binary: Path, registry: str, tmp_path_factory: pytest.TempPathFactory
) -> Iterator[Versions]:
    """Publishes once; every test downloads into a home of its own."""
    work = tmp_path_factory.mktemp("arrival")
    publisher = OcxRunner(ocx_binary, work / "home", registry)
    with ocx_image(publisher, work / "image") as image:
        published, logs = {}, {}
        for version in (LOCKED, DECOY, NAMED):
            logs[version] = work / f"{version}.jsonl"
            program, _ = write_stand_in(
                work / version, version=version, log=logs[version]
            )
            published[version] = image.publish(version, program_files(program))
        if _WINDOWS:
            probe = compile_native("probe", _PROBE_RS.replace("VERSION_VALUE", PROBE))
        else:
            probe = python_script(work / "probe", f"VERSION = {PROBE!r}\n" + _PROBE_PY)
        published[PROBE] = image.publish(PROBE, program_files(probe))
        yield Versions(image, published, logs)


@pytest.fixture()
def installed(ocx: OcxRunner, tmp_path: Path, versions: Versions) -> OcxRunner:
    """The installed OCX with a fresh home; no project above ``tmp_path`` reaches it."""
    for log in versions.logs.values():
        log.unlink(missing_ok=True)
    versions.image.apply(ocx)
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    return ocx


def _project(ocx: OcxRunner, directory: Path, versions: Versions, version: str) -> Path:
    """A project that locks ``version``; returns its directory."""
    table = self_table(version, version, versions.published[version].digest)
    write_project(ocx, directory, use_version=version, lock_self=table)
    return directory


def _arrived(versions: Versions) -> dict[str, list[list[str]]]:
    """The argument lists each stand-in received, version queries left out."""
    return {
        version: [call["argv"] for call in recorded(log)]
        for version, log in versions.logs.items()
    }


def _only(
    version: str | None, argv: list[str] | None = None
) -> dict[str, list[list[str]]]:
    return {name: [argv] if name == version else [] for name in (LOCKED, DECOY, NAMED)}


def _bytes(text: str) -> bytes:
    return text.encode("utf-8", "surrogateescape")


# ---------------------------------------------------------------------------
# Everything that is sent arrives
# ---------------------------------------------------------------------------


@pytest.mark.smoke
@pytest.mark.parametrize("source", ["flag", "variable", "lock"])
def test_arrival_is_unchanged(
    installed: OcxRunner, tmp_path: Path, versions: Versions, source: str
) -> None:
    """Only the choice differs from what was sent: its flag is gone and the handover variables are set.

    A choice from the lock carries the locked digest alone in the marker and leaves
    ``OCX_USE_VERSION`` as it was; a flag or a variable travels as ``<tag>@<digest>``.
    """
    cwd = (
        _project(installed, tmp_path / "project", versions, LOCKED)
        / "from here"
        / "and there"
    )
    cwd.mkdir(parents=True)
    chosen = LOCKED if source == "lock" else NAMED
    digest = versions.published[chosen].digest
    choice = digest if source == "lock" else f"{chosen}@{digest}"
    starter = installed.json("--offline", "version")["version"]
    typed = [
        "frobnicate",
        "--new-flag",
        "a b",
        "",
        'say "hi"',
        "it's",
        "two\nlines",
        "--",
        "--use-version",
        "1",
    ]
    args = ["--use-version", NAMED, *typed] if source == "flag" else typed

    env = {
        **installed.env,
        "ODD_VALUE": 'quote " and\nline',
        "EMPTY_VALUE": "",
        "lower_case": "kept",
    }
    env["RECORDER_EXIT"] = "7"
    if not _WINDOWS:
        env["NOT_TEXT"] = os.fsdecode(b"\xff\xfe value")
        env[os.fsdecode(b"NAME_\xff")] = "kept"
    if source == "variable":
        env["OCX_USE_VERSION"] = NAMED
    if source == "lock":
        # Left over from elsewhere: the pin stays, the installed path is written anew, the depth is raised.
        env |= {
            "OCX_BINARY_PIN": str(tmp_path / "pinned"),
            "__OCX_INSTALLED": str(tmp_path / "gone" / "ocx"),
            "__OCX_LAUNCHER_DEPTH": "3",
        }
    stdin = b"first line\nsecond \x00 \xff without an end"

    # The first start downloads the version, the second finds it installed.
    results = [
        run_limited([installed.binary, *args], env=env, cwd=cwd, stdin=stdin)
        for _ in range(2)
    ]

    for result in results:
        assert (result.returncode, result.stdout) == (7, ""), result.stderr
    assert results[1].stderr == "", "a handover prints nothing"
    assert _arrived(versions) == {**_only(None), chosen: [typed, typed]}
    program = install_version(installed, versions.image.ref(digest))
    expected = dict(env)
    expected["__OCX_HANDOVER"] = (
        f"1 {starter} {'locked' if source == 'lock' else 'call'} {choice} {os.path.realpath(program)}"
    )
    expected["__OCX_INSTALLED"] = os.path.realpath(installed.binary)
    expected["__OCX_LAUNCHER_DEPTH"] = "4" if source == "lock" else "1"
    if source != "lock":
        expected["OCX_USE_VERSION"] = choice
    for call in recorded(versions.logs[chosen]):
        assert call["env"] == expected
        assert Path(call["cwd"]) == cwd.resolve()
        assert _bytes(call["stdin"]) == stdin


# ---------------------------------------------------------------------------
# Options that the installed OCX does not know
# ---------------------------------------------------------------------------


def test_the_fixture_has_every_unknown_option_case() -> None:
    # 4 spellings; after the word 4 companions; ahead of it, `--use-version` in both orders makes a fifth.
    assert len(_UNKNOWN_OPTIONS) == 4 * (4 + 5) == 36
    assert len({case["name"] for case in _UNKNOWN_OPTIONS}) == 36
    for case in _UNKNOWN_OPTIONS:
        assert (
            case["lock"] == LOCKED
            and case["flag"] in (None, NAMED)
            and case["variable"] is None
        ), case["name"]
        assert isinstance(case["exit_code"], int), case["name"]


@pytest.mark.parametrize("case", _UNKNOWN_OPTIONS, ids=lambda case: case["name"])
def test_unknown_options(
    installed: OcxRunner, tmp_path: Path, versions: Versions, case: dict
) -> None:
    """The version, the exact argument list and the exit code that the frozen fixture gives.

    Where a case names ``--project``, that directory holds the locked project and the working
    directory holds a project that locks another version, so a lost ``--project`` is seen.
    """
    if case["project"] is None:
        cwd = _project(installed, tmp_path / "project", versions, case["lock"])
    else:
        cwd = _project(installed, tmp_path / "project", versions, DECOY)
        _project(installed, cwd / case["project"], versions, case["lock"])

    result = run_limited(
        [installed.binary, *case["arguments"]], env=installed.env, cwd=cwd
    )

    assert (result.returncode, result.stdout) == (case["exit_code"], ""), result.stderr
    version = {"flag": case["flag"], "lock": case["lock"], "installed": None}[
        case["runs"]
    ]
    assert _arrived(versions) == _only(version, case["forwarded"]), result.stderr
    if version is None:
        # The installed OCX answers for itself and names the option it does not know.
        unknown = "-X" if "-X" in case["arguments"] else "--new-flag"
        assert f"'{unknown}'" in result.stderr, result.stderr


# ---------------------------------------------------------------------------
# `--use-version` further right
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("flag", "typed"),
    [
        ([], ["pull", "--use-version", NAMED]),
        ([], ["--new-switch", "pull", f"--use-version={NAMED}"]),
        ([], ["exec", "--", "tool", "--use-version", NAMED]),
        ([], ["--", "--use-version", NAMED]),
        (["--use-version", LOCKED], ["pull", "--use-version", NAMED]),
        (
            ["--use-version", LOCKED],
            ["exec", "--use-version", NAMED, "--", "tool", f"--use-version={NAMED}"],
        ),
    ],
    ids=[
        "after the word",
        "equals form",
        "after the word and --",
        "after --",
        "beside a flag",
        "twice beside a flag",
    ],
)
def test_use_version_after_the_word_is_forwarded(
    installed: OcxRunner,
    tmp_path: Path,
    versions: Versions,
    flag: list[str],
    typed: list[str],
) -> None:
    cwd = _project(installed, tmp_path / "project", versions, LOCKED)

    result = run_limited([installed.binary, *flag, *typed], env=installed.env, cwd=cwd)

    assert (result.returncode, result.stdout) == (0, ""), result.stderr
    assert _arrived(versions) == _only(LOCKED, typed)


def test_use_version_after_the_word_reaches_the_tool(
    installed: OcxRunner, tmp_path: Path, versions: Versions
) -> None:
    """With ``none`` the installed OCX runs the tool itself; only the flag ahead of the word is its own."""
    cwd = _project(installed, tmp_path / "project", versions, LOCKED)
    tool, log = write_stand_in(tmp_path / "tool", version=None, name="tool")
    words = ["--use-version", NAMED, f"--use-version={NAMED}", "--", "--use-version"]

    result = run_limited(
        [installed.binary, "--use-version", "none", "exec", "--", tool, *words],
        env=installed.env,
        cwd=cwd,
    )

    assert (result.returncode, result.stdout) == (0, ""), result.stderr
    assert [call["argv"] for call in recorded(log)] == [words]
    assert _arrived(versions) == _only(None)


# ---------------------------------------------------------------------------
# Odd arguments
# ---------------------------------------------------------------------------

# One argument may hold 128 KiB on Linux; a whole Windows command line 32 KiB.
_LONG = "x" * (8_000 if _WINDOWS else 100_000)
_ODD = [
    "",
    " spaced  out ",
    'a "double" quote',
    "a 'single' quote",
    "two\nlines\r\nand\ttabs",
    "--",
    "-",
    _LONG,
    "$HOME $(id) `id` ; | & < > * ? [a] {b,c} ~ # ! ^ %PATH% \\",
    *([] if _WINDOWS else [os.fsdecode(b"not \xff\xfe text")]),
]


@pytest.mark.parametrize(
    "place", ["ahead of the word", "as the word", "after the word", "after --"]
)
def test_odd_arguments(
    installed: OcxRunner, tmp_path: Path, versions: Versions, place: str
) -> None:
    """Byte for byte. Ahead of the word an odd text can only be part of an option, else it is the word."""
    cwd = _project(installed, tmp_path / "project", versions, LOCKED)
    flag = ["--use-version", NAMED]
    # Each line as (ahead of the flag, after it).
    if place == "ahead of the word":
        options = [f"--new-flag={odd}" for odd in _ODD]
        # Short letters; none of them is `c`, `l` or `g`, which would mean something.
        options += ["-X 'q' \"r\"\n", *([] if _WINDOWS else [os.fsdecode(b"-\xff")])]
        lines = [(options, ["pull"]), ([], [*options, "pull"])]
    elif place == "as the word":
        lines = [([], [word, "tail", word]) for word in _ODD if word != "--"]
    elif place == "after the word":
        lines = [([], ["pull", *_ODD, "--use-version", NAMED])]
    else:
        lines = [([], ["--", *_ODD]), ([], ["pull", "--", *_ODD])]

    for ahead, rest in lines:
        result = run_limited(
            [installed.binary, *ahead, *flag, *rest], env=installed.env, cwd=cwd
        )
        assert (result.returncode, result.stdout) == (0, ""), (
            f"{rest[:2]!r}: {result.stderr[-2000:]}"
        )

    assert _arrived(versions) == {
        **_only(None),
        NAMED: [[*ahead, *rest] for ahead, rest in lines],
    }

    if place == "as the word":
        # The installed OCX takes the word itself: a refusal, never a panic. No system has a text for
        # this one: on Unix two bytes that are not UTF-8, on Windows two halves of surrogate pairs.
        word = "not-\udcff\udcfe-a-command"
        refused = run_limited(
            [installed.binary, "--use-version", "none", word],
            env=installed.env,
            cwd=cwd,
        )
        assert refused.returncode == 64, refused.stderr[-2000:]


# ---------------------------------------------------------------------------
# Streams, terminal and signals
# ---------------------------------------------------------------------------


def _warm(installed: OcxRunner, tmp_path: Path) -> list[str]:
    """Installs the probe, so that no download runs beside what is measured; returns the call of it."""
    call = [str(installed.binary), "--use-version", PROBE]
    result = run_limited([*call, "warm"], env=installed.env, cwd=tmp_path)
    assert (result.returncode, result.stdout) == (0, ""), result.stderr
    return call


def _report(report: Path) -> dict:
    return json.loads(report.read_text(encoding="utf-8"))


def _ready(report: Path, process: subprocess.Popen[bytes]) -> dict:
    """The first report of the probe; ``limited`` ends the process, and with it this wait."""
    while not report.exists():
        if process.poll() is not None:
            said = process.stderr.read() if process.stderr else b""
            pytest.fail(
                f"ended with {process.returncode} before the probe was ready: {said!r}"
            )
        time.sleep(0.02)
    return _report(report)


def _piped_input(installed: OcxRunner, tmp_path: Path, versions: Versions) -> None:
    # Far more than a pipe buffers, every byte value, on the first start, which also downloads.
    stdin = bytes(range(256)) * 4096
    env = {**installed.env, "RECORDER_EXIT": "7"}

    result = run_limited(
        [installed.binary, "--use-version", NAMED, "read"],
        env=env,
        cwd=tmp_path,
        stdin=stdin,
    )

    assert (result.returncode, result.stdout) == (7, ""), result.stderr
    (call,) = recorded(versions.logs[NAMED])
    assert call["argv"] == ["read"]
    received = _bytes(call["stdin"])
    assert (len(received), received == stdin) == (len(stdin), True)


def _terminal(installed: OcxRunner, tmp_path: Path, versions: Versions) -> None:
    call = _warm(installed, tmp_path)
    report = tmp_path / "report"
    env = {**installed.env, "PROBE_REPORT": str(report)}

    if _WINDOWS:
        ran = subprocess.run(
            [*call, "tty"],
            env=env,
            cwd=tmp_path,
            creationflags=subprocess.CREATE_NEW_CONSOLE,
            timeout=30,
            check=False,
        )
        assert ran.returncode == 0
    else:
        transcript = pty_session(
            [*call, "tty"], [], cwd=tmp_path, env=env, timeout=30, controlling_tty=True
        )
        assert transcript == "", "a handover prints nothing"

    said = _report(report)
    assert (said["argv"], said["tty"]) == (["tty"], [True, True, True])


def _interrupt(installed: OcxRunner, tmp_path: Path, versions: Versions) -> None:
    call = _warm(installed, tmp_path)
    report = tmp_path / "report"
    env = {**installed.env, "PROBE_REPORT": str(report)}

    if _WINDOWS:
        with limited([*call, "wait"], env=env, cwd=tmp_path) as process:
            _ready(report, process)
            process.send_signal(signal.CTRL_BREAK_EVENT)
            out, err = process.communicate()
        assert (process.returncode, out, err) == (42, b"", b"")
        assert _report(report)["signal"] == "CTRL_BREAK"
        return

    import pty

    master, slave = pty.openpty()
    # The new session takes the terminal as its own and becomes the installed OCX.
    take = "import fcntl,os,sys,termios; fcntl.ioctl(0, termios.TIOCSCTTY, 0); os.execv(sys.argv[1], sys.argv[1:])"
    command = [sys.executable, "-S", "-c", take, *call, "wait"]
    try:
        with limited(
            command, env=env, cwd=tmp_path, stdin=slave, stdout=slave, stderr=slave
        ) as process:
            os.close(slave)
            said = _ready(report, process)
            os.write(master, b"\x03")
            process.wait()
    finally:
        with contextlib.suppress(OSError):
            os.close(slave)
        os.close(master)

    assert said["pid"] == process.pid, "the started version is the same process"
    assert (process.returncode, _report(report)["signal"]) == (42, "SIGINT")


def _signal_to_the_installed_ocx(
    installed: OcxRunner, tmp_path: Path, versions: Versions
) -> None:
    call = _warm(installed, tmp_path)
    report = tmp_path / "report"
    env = {**installed.env, "PROBE_REPORT": str(report)}

    with limited([*call, "wait"], env=env, cwd=tmp_path) as process:
        said = _ready(report, process)
        os.kill(process.pid, signal.SIGTERM)  # the process alone, never its group
        out, err = process.communicate()

    assert said["pid"] == process.pid, "the started version is the same process"
    assert (process.returncode, out, err) == (43, b"", b"")
    assert _report(report)["signal"] == "SIGTERM"


def _end_of_the_installed_ocx(
    installed: OcxRunner, tmp_path: Path, versions: Versions
) -> None:
    call = _warm(installed, tmp_path)
    report = tmp_path / "report"
    env = {**installed.env, "PROBE_REPORT": str(report)}

    # No pipes: a survivor would hold them and hide behind the time limit.
    with limited(
        [*call, "tree"],
        env=env,
        cwd=tmp_path,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    ) as process:
        said = _ready(report, process)
        process.kill()  # the waiting OCX alone
        process.wait()
        assert wait_gone(said["pid"]), "the started version outlived the installed OCX"
        assert wait_gone(said["tool"]), "the tool outlived the installed OCX"


@pytest.mark.smoke
@pytest.mark.parametrize(
    "check",
    [
        pytest.param(_piped_input, id="piped input"),
        pytest.param(_terminal, id="terminal"),
        pytest.param(_interrupt, id="interrupt"),
        pytest.param(
            _signal_to_the_installed_ocx,
            id="signal to the installed ocx",
            marks=pytest.mark.skipif(_WINDOWS, reason="signals are a Unix matter"),
        ),
        pytest.param(
            _end_of_the_installed_ocx,
            id="end of the installed ocx",
            marks=pytest.mark.skipif(
                not _WINDOWS, reason="only Windows keeps a waiting OCX"
            ),
        ),
    ],
)
def test_streams_and_interrupts(
    installed: OcxRunner, tmp_path: Path, versions: Versions, check
) -> None:
    check(installed, tmp_path, versions)
