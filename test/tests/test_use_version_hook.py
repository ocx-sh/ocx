# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The prompt hook in a project that names an OCX version.

The installed OCX is the build under test, outside the package store. The versions that a project
names are stand-ins, installed and recorded, so that there is something to start: the start log has
to show when the prompt starts one. Where the project's tools come from the chosen version, that is
the second build of ``ocx``, or a stand-in that prints a given report.
"""

from __future__ import annotations

import dataclasses
import hashlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import time
from collections.abc import Iterator, Mapping
from pathlib import Path

import pytest

from src.helpers import make_package, make_package_with_entrypoints, write_home_config
from src.launcher_fixtures import compile_native, python_script
from src.runner import OcxRunner
from src.toolchain_fixtures import toolchain_home
from src.use_version import (
    EXECUTABLE,
    PROCESS_LIMIT_SECONDS,
    SECOND_VERSION,
    OcxImage,
    Published,
    SecondBuild,
    StartLog,
    behind_starter,
    break_program,
    install_version,
    limited,
    ocx_image,
    program_files,
    run_limited,
    self_table,
    wait_gone,
    write_project,
    write_record,
    write_stand_in,
)

pytestmark = [
    pytest.mark.command("self_group/activate", "pull", "shell_allow"),
    pytest.mark.requires_testing_build,
]

_STATE = "__OCX_ENV_STATE"
_CHECKPOINT = "__OCX_ENV_PWD"
_PROMPT = ("--format", "json", "self", "activate", "--reconcile", "--shell=nushell")


@dataclasses.dataclass(frozen=True)
class Answer:
    """What one prompt leaves of the project."""

    path: list[str]
    """The ``PATH`` entries of the shell, after it, that lie in the project or in the package store."""
    hints: list[str]
    """The lines of standard error that name the project."""


@dataclasses.dataclass
class World:
    ocx: OcxRunner
    tmp: Path
    log: StartLog
    tool: str
    """A tool of the projects, as ``registry/repository:tag``."""
    versions: Mapping[str, Published]
    image: OcxImage = dataclasses.field(kw_only=True)
    shell: dict[str, str] = dataclasses.field(default_factory=dict)
    """What the prompts so far changed in the environment of one shell."""
    checkpointed: bool = False
    """Whether the last prompt told the shell that it need not run again."""

    def setup(self, *args: str, cwd: Path) -> None:
        """A step the user takes: the installed OCX alone, not logged."""
        result = run_limited(
            [self.ocx.binary, *args],
            env={**self.ocx.env, "OCX_USE_VERSION": "none"},
            cwd=cwd,
        )
        assert result.returncode == 0, f"setup {args} failed:\n{result.stderr}"

    def lock_self(self, version: str) -> str:
        return self_table(version, version, self.versions[version].digest)

    def project(self, name: str, *, version: str = "0.8.3", activate: str = "bin", tool: str | None = None) -> Path:
        """A project that names ``version``. Its lock command consents to the project, not to the version."""
        body = (
            f'activate = "{activate}"\n\n[env]\nPROJECT_VAR = "from the file"\n\n[tools]\ntool = "{tool or self.tool}"\n'
        )
        directory = self.tmp / name
        write_project(
            self.ocx,
            directory,
            use_version=version,
            lock_self=self.lock_self(version),
            body=body,
        )
        return directory

    def pull(self, project: Path) -> None:
        """Renders the launchers and consents to the lock as it stands, version included."""
        self.setup("pull", cwd=project)

    def stamp(self) -> Path:
        stamps = list((self.ocx.ocx_home / "state" / "projects").glob("*/consent.json"))
        assert len(stamps) == 1, stamps
        return stamps[0]

    @property
    def tool_source(self) -> str:
        """The ``registry/repository`` of the tool, as a namespaces grant names it."""
        return self.tool.rsplit(":", 1)[0]

    def grant(self, *namespaces: str) -> None:
        """Puts a ``[shell.consent] namespaces`` grant in place of the one of this test before."""
        config = self.ocx.ocx_home / "config.toml"
        text = config.read_text(encoding="utf-8") if config.exists() else ""
        base = text.split("\n[shell.consent]\n")[0]
        write_home_config(
            self.ocx,
            f"{base}\n[shell.consent]\nnamespaces = {{ include = {json.dumps(list(namespaces))} }}\n",
        )

    def new_shell(self) -> None:
        self.shell = {}

    def prompt(self, project: Path, env: Mapping[str, str] | None = None) -> Answer:
        """One prompt of an open shell. A new shell's first one prints nothing, so it runs outside every project."""
        if _STATE not in self.shell:
            elsewhere = self.tmp / "elsewhere"
            elsewhere.mkdir(exist_ok=True)
            self.next_prompt(elsewhere)
        return self.next_prompt(project, env)

    def next_prompt(self, project: Path, env: Mapping[str, str] | None = None) -> Answer:
        shell = {**self.ocx.env, **self.shell}
        result = run_limited(
            [self.ocx.binary, *_PROMPT, f"--shell-pid={os.getpid()}"],
            env={**shell, **self.log.env, **(env or {})},
            cwd=project,
        )
        assert result.returncode == 0, result.stderr
        plan = json.loads(result.stdout)
        self.checkpointed = any(entry["key"] == _CHECKPOINT and entry["value"] for entry in plan["sets"])
        _apply(shell, plan)
        self.shell = {key: value for key, value in shell.items() if self.ocx.env.get(key) != value}
        owned = (project, self.ocx.ocx_home / "packages")
        return Answer(
            path=[
                value
                for value in shell["PATH"].split(os.pathsep)
                if any(Path(value).is_relative_to(root) for root in owned)
            ],
            hints=[line for line in result.stderr.splitlines() if f"ocx: {project}" in line],
        )

    def changes(self) -> dict[str, str]:
        """What the prompts changed for the user: the hook's own two variables left out."""
        return {key: value for key, value in self.shell.items() if key not in (_STATE, _CHECKPOINT)}

    def real_version(self, build: SecondBuild) -> None:
        """Installs the second build as the version it reports, with its record."""
        published = self.image.publish(SECOND_VERSION, program_files(build.program))
        install_version(self.ocx, self.image.ref(published.digest))
        write_record(self.ocx.ocx_home, published.digest, published.leaf, SECOND_VERSION)
        self.versions = {**self.versions, SECOND_VERSION: published}

    def reporting_version(self, version: str) -> Path:
        """Installs a stand-in that reports ``version`` and prints ``report`` of the returned directory.

        It hangs, with a child of its own, while ``hang`` is there, and copies a lock as ``swap`` says.
        """
        control = self.tmp / f"control-{version}"
        control.mkdir()
        if sys.platform == "win32":
            program = control / EXECUTABLE
            shutil.copy2(compile_native("reporter", _REPORTER_RS), program)
            program.with_suffix(".cfg").write_text(f"{control}\n{version}\n", encoding="utf-8")
        else:
            source = f"CONTROL = {str(control)!r}\nVERSION = {version!r}\n{_REPORTER}"
            program = python_script(control / "ocx", source)
        published = self.image.publish(
            version, behind_starter(self.tmp / f"starter-{version}", program, version=version, log=self.log)
        )
        install_version(self.ocx, self.image.ref(published.digest))
        write_record(self.ocx.ocx_home, published.digest, published.leaf, version)
        self.versions = {**self.versions, version: published}
        return control

    def asked(self) -> list[tuple[str, tuple[str, ...]]]:
        """``started``, without the words that name the program."""
        return [(version, words) for version, words in self.started() if "env" in words]

    def started(self) -> list[tuple[str, tuple[str, ...]]]:
        """Each OCX that started beside the prompts themselves, version queries included."""
        return [
            (line.version, line.words)
            for line in self.log.lines()
            if line.words[: len(_PROMPT) - 1] != _PROMPT[:-1]
        ]


_REPORTER = """
import json, os, shutil, subprocess, sys

def there(name):
    return os.path.join(CONTROL, name)

if sys.argv[1:] == ["--format", "json", "version"]:
    print(json.dumps({"version": VERSION}))
    sys.exit(0)
with open(there("arguments"), "w") as arguments:
    arguments.write("\\n".join(sys.argv[1:]))
with open(there("asked"), "w") as asked:
    for name in ("OCX_HOME", "__OCX_HANDOVER"):
        print(os.environ.get(name, ""), file=asked)
if os.path.exists(there("hang")):
    child = subprocess.Popen(["sleep", "600"])
    with open(there("pids"), "w") as pids:
        pids.write(f"{os.getpid()} {child.pid}")
    child.wait()
if os.path.exists(there("swap")):
    with open(there("swap")) as swap:
        shutil.copyfile(*swap.read().splitlines())
with open(there("report"), "rb") as report:
    sys.stdout.buffer.write(report.read())
if os.path.exists(there("exit")):
    sys.stdout.flush()
    with open(there("exit")) as code:
        sys.exit(int(code.read()))
"""

_REPORTER_RS = r"""
use std::io::Write;
use std::process::Command;
fn main() {
    let own = std::env::current_exe().expect("own path");
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments == ["--sleep"] {
        std::thread::sleep(std::time::Duration::from_secs(600));
        return;
    }
    let config = std::fs::read_to_string(own.with_extension("cfg")).expect("config");
    let mut lines = config.lines();
    let control = std::path::PathBuf::from(lines.next().expect("control"));
    let version = lines.next().expect("version");
    if arguments == ["--format", "json", "version"] {
        println!("{{\"version\": \"{version}\"}}");
        return;
    }
    let seen: String = ["OCX_HOME", "__OCX_HANDOVER"]
        .map(|name| std::env::var(name).unwrap_or_default() + "\n")
        .concat();
    std::fs::write(control.join("arguments"), arguments.join("\n")).expect("arguments");
    std::fs::write(control.join("asked"), seen).expect("asked");
    if control.join("hang").exists() {
        let mut child = Command::new(&own).arg("--sleep").spawn().expect("sleeper");
        std::fs::write(control.join("pids"), format!("{} {}", std::process::id(), child.id())).expect("pids");
        child.wait().expect("sleeper");
    }
    if let Ok(swap) = std::fs::read_to_string(control.join("swap")) {
        let mut lines = swap.lines();
        std::fs::copy(lines.next().expect("source"), lines.next().expect("target")).expect("swap");
    }
    let report = std::fs::read(control.join("report")).expect("report");
    std::io::stdout().write_all(&report).expect("report");
    if let Ok(code) = std::fs::read_to_string(control.join("exit")) {
        std::io::stdout().flush().expect("report");
        std::process::exit(code.trim().parse().expect("exit code"));
    }
}
"""


def _report(control: Path, *rows: tuple[str, str]) -> None:
    """A report of package rows of kind ``constant``."""
    items = [{"key": key, "value": value, "kind": "constant", "package": _PACKAGE} for key, value in rows]
    (control / "report").write_text(json.dumps({"schema_version": 9, "items": items}), encoding="utf-8")


_PACKAGE = "example.com/tool@sha256:" + "0" * 64


def _apply(shell: dict[str, str], plan: dict[str, list]) -> None:
    """Does with the plan what the hook of a shell does."""
    for key, element, separator in plan["removes"]:
        separator = separator or os.pathsep
        shell[key] = separator.join(part for part in shell[key].split(separator) if part != element)
    for key, prior in plan["restores"]:
        if prior is None:
            shell.pop(key, None)
        else:
            shell[key] = prior
    for entry in plan["sets"]:
        key, value = entry["key"], entry["value"]
        if entry["type"] == "constant":
            shell[key] = value
            continue
        separator = entry.get("separator", os.pathsep)
        rest = [part for part in shell.get(key, "").split(separator) if part not in ("", value)]
        shell[key] = separator.join([value, *rest])


def _launchers(project: Path) -> str:
    return str(toolchain_home(project) / "active" / "bin")


@pytest.fixture()
def world(ocx: OcxRunner, tmp_path: Path, unique_repo: str) -> Iterator[World]:
    # No project above the test's own directory may take part.
    ocx.env["OCX_CEILING_PATH"] = str(tmp_path)
    tool = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    log = StartLog(tmp_path / "starts")
    with ocx_image(ocx, tmp_path / "image", indexed=False) as image:
        image.apply(ocx)
        versions = {version: _installed(ocx, tmp_path, image, version, log) for version in ("0.8.3", "0.9.1")}
        yield World(ocx, tmp_path, log, tool.fq, versions, image=image)


def _installed(ocx: OcxRunner, tmp: Path, image: OcxImage, version: str, log: StartLog) -> Published:
    """A stand-in that reports ``version``, installed with its record."""
    program, _ = write_stand_in(tmp / f"stand-in-{version}", version=version)
    published = image.publish(version, behind_starter(tmp / f"starter-{version}", program, version=version, log=log))
    install_version(ocx, image.ref(published.digest))
    write_record(ocx.ocx_home, published.digest, published.leaf, version)
    return published


def test_a_large_lock_without_consent_leaves_the_prompt_alone(world: World) -> None:
    """A lock that nobody approved is refused by its size, well formed or not, inside the process limit."""
    project = world.project("app")
    lock = project / "ocx.lock"
    well_formed = lock.read_text(encoding="utf-8") + "# " + "x" * (3 * 1024 * 1024) + "\n"
    for text in (well_formed, "[[tool]]\nname = @\n" * 200_000):
        lock.write_text(text, encoding="utf-8")
        world.new_shell()
        answer = world.prompt(project)
        assert answer.path == [], answer
        assert len(answer.hints) == 1 and "is not activated" in answer.hints[0], answer


@pytest.mark.parametrize(
    ("value", "named"),
    [('"shims"', '"shims"'), ("true", "of type boolean")],
    ids=["later-value", "no-string"],
)
def test_an_unknown_activate_value_of_another_version_activates_nothing(
    world: World, value: str, named: str
) -> None:
    """A later release may add a mode, and neither the widest one nor the user's variable is a stand-in for it."""
    project = world.project("app")
    world.pull(project)
    manifest = project / "ocx.toml"
    text = manifest.read_text(encoding="utf-8")
    manifest.write_text(text.replace('activate = "bin"', f"activate = {value}"), encoding="utf-8")

    hint = f"ocx: {project}: ocx.toml has an unknown `activate` value {named}; no project tools"
    assert world.prompt(project) == Answer([], [hint])
    assert world.asked() == [], "no version is asked for tools that nothing will apply"

    world.new_shell()
    assert world.prompt(project, env={"OCX_TOOLCHAIN_ACTIVATE": "bin"}) == Answer([], [hint])
    assert world.asked() == []


def test_an_unknown_activate_value_in_a_pinned_shell_loads_the_environment(world: World) -> None:
    """The user opened that shell for this project, so the mode of the file has no say, unknown or not."""
    control = world.reporting_version("0.9.3")
    _report(control, ("FROM_REPORT", "yes"))
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)
    opened = run_limited(
        [world.ocx.binary, "shell"],
        stdin="import os\nprint(os.environ['__OCX_ENV_STATE'])\n",
        env={**world.ocx.env, "OCX_USE_VERSION": "none", "SHELL": sys.executable},
        cwd=project,
    )
    assert opened.returncode == 0, opened.stderr
    manifest = project / "ocx.toml"
    text = manifest.read_text(encoding="utf-8")
    manifest.write_text(text.replace('activate = "env"', 'activate = "shims"'), encoding="utf-8")
    world.shell[_STATE] = opened.stdout.strip()

    assert world.prompt(project).hints == []
    assert world.shell["FROM_REPORT"] == "yes"


def test_consent_follows_the_lock_bytes(world: World) -> None:
    """A lock that only a later OCX can parse keeps the consent given to its bytes, and no other."""
    project = world.project("app")
    world.pull(project)
    assert world.prompt(project) == Answer([_launchers(project)], [])

    lock = project / "ocx.lock"
    lock.write_text(lock.read_text(encoding="utf-8") + "\n[of_a_later_ocx]\nkey = 1\n", encoding="utf-8")
    # What the project's version records when it consents to the lock it wrote.
    stamp = json.loads(world.stamp().read_text(encoding="utf-8"))
    stamp["lock_digest"] = f"sha256:{hashlib.sha256(lock.read_bytes()).hexdigest()}"
    world.stamp().write_text(json.dumps(stamp), encoding="utf-8")
    world.new_shell()
    assert world.prompt(project) == Answer([_launchers(project)], [])

    lock.write_bytes(lock.read_bytes().replace(b"key = 1", b"key = 2"))
    changed = world.prompt(project)
    assert changed.path == []
    assert len(changed.hints) == 1 and "is not activated" in changed.hints[0], changed.hints
    assert world.prompt(project).hints == [], "the hint comes once for each state of the files"
    assert world.started() == []


def test_consent_covers_the_ocx_version(world: World, second_build: SecondBuild) -> None:
    """A changed ``[self]`` is not used before a command consented to it, and no grant for tools covers it."""
    project = world.project("app")
    world.pull(project)
    assert world.prompt(project) == Answer([_launchers(project)], [])

    # A pull of the repository brings another version.
    manifest, lock = project / "ocx.toml", project / "ocx.lock"
    manifest.write_text(manifest.read_text(encoding="utf-8").replace('"0.8.3"', '"0.9.1"'), encoding="utf-8")
    lock.write_text(
        lock.read_text(encoding="utf-8").replace(world.lock_self("0.8.3"), world.lock_self("0.9.1")),
        encoding="utf-8",
    )
    changed = world.prompt(project)
    assert changed.path == []
    assert len(changed.hints) == 1, changed.hints
    assert "ocx 0.9.1" in changed.hints[0] and "`ocx pull`" in changed.hints[0], changed.hints
    assert world.prompt(project).hints == []

    world.pull(project)
    assert world.prompt(project) == Answer([_launchers(project)], [])

    # A grant for the tools' namespace alone, as a user with a grant for their own packages has it.
    world.stamp().unlink()
    world.grant(world.tool_source)
    world.new_shell()
    refused = world.prompt(project)
    assert refused.path == []
    assert len(refused.hints) == 1 and "which has no consent" in refused.hints[0], refused.hints
    # The same for a shell that would take the tools themselves.
    manifest.write_text(manifest.read_text(encoding="utf-8").replace('"bin"', '"env"'), encoding="utf-8")
    world.new_shell()
    assert world.prompt(project).path == []
    assert world.started() == []

    manifest.write_text(manifest.read_text(encoding="utf-8").replace('"env"', '"bin"'), encoding="utf-8")
    world.grant(world.tool_source, "ocx.sh/ocx")
    world.new_shell()
    assert world.prompt(project) == Answer([_launchers(project)], [])
    assert world.started() == []

    # And with the tools themselves, which the version reports once it is consented to.
    world.grant()
    world.new_shell()
    world.real_version(second_build)
    project = world.project("tools", activate="env")
    world.pull(project)
    lock = project / "ocx.lock"
    manifest = project / "ocx.toml"
    manifest.write_text(manifest.read_text(encoding="utf-8").replace('"0.8.3"', f'"{SECOND_VERSION}"'), "utf-8")
    lock.write_text(
        lock.read_text(encoding="utf-8").replace(world.lock_self("0.8.3"), world.lock_self(SECOND_VERSION)),
        encoding="utf-8",
    )

    changed = world.prompt(project)
    assert changed.path == [] and "PROJECT_VAR" not in world.shell
    assert len(changed.hints) == 1 and "which has no consent" in changed.hints[0], changed.hints
    assert world.started() == []

    world.pull(project)
    pulled = world.prompt(project)
    assert len(pulled.path) == 1 and pulled.hints == [], pulled
    assert world.shell["PROJECT_VAR"] == "from the file"
    assert [version for version, _ in world.asked()] == [SECOND_VERSION]


def test_launcher_directory_from_a_clone_is_not_used(world: World) -> None:
    """Consent through namespaces does not put a directory on ``PATH`` that this machine did not render."""
    project = world.project("clone")
    world.stamp().unlink()
    world.grant(world.tool_source, "ocx.sh/ocx")
    home = toolchain_home(project)
    # A clone brings its own toolchain directory in place of the one the lock command made here.
    shutil.rmtree(project / ".ocx", ignore_errors=True)
    planted = home / "shells" / "default" / "bin"
    planted.mkdir(parents=True)
    (planted / "tool").write_text("#!/bin/sh\necho planted\n", encoding="utf-8")
    (planted / "tool").chmod(0o755)
    if sys.platform == "win32":
        import _winapi

        _winapi.CreateJunction(str(home / "shells" / "default"), str(home / "active"))
    else:
        os.symlink(os.path.join("shells", "default"), home / "active")

    answer = world.prompt(project)
    assert answer.path == []
    assert len(answer.hints) == 1 and "has not been rendered" in answer.hints[0], answer.hints
    assert world.started() == []

    # The same project and grant, rendered here: now there is a directory to use.
    world.pull(project)
    world.new_shell()
    assert world.prompt(project) == Answer([_launchers(project)], [])


def test_a_tool_skipped_here_gets_no_link_back(world: World) -> None:
    """The prompt repairs the links of a project on another version, except for a tool ``platforms`` leaves out."""
    project = world.project("app")
    world.pull(project)
    link = toolchain_home(project) / "links" / "default" / "tool"
    link.unlink()
    world.prompt(project)
    assert os.path.lexists(link), "a tool used here is linked again"

    manifest = project / "ocx.toml"
    elsewhere = "linux" if sys.platform == "win32" else "windows"
    skipped = f'{{ package = "{world.tool}", platforms = ["{elsewhere}"] }}'
    manifest.write_text(manifest.read_text(encoding="utf-8").replace(f'"{world.tool}"', skipped), encoding="utf-8")
    world.setup("lock", cwd=project)
    world.pull(project)
    assert not os.path.lexists(link)
    world.new_shell()
    assert world.prompt(project) == Answer([_launchers(project)], [])
    assert not os.path.lexists(link)


@pytest.mark.parametrize("activate", ["bin", "env"])
def test_variable_does_not_replace_project_consent(world: World, activate: str) -> None:
    """``OCX_USE_VERSION`` chooses the version; whether the project may apply is another question."""
    project = world.project("app", activate=activate)
    world.pull(project)
    world.stamp().unlink()
    chosen = {"OCX_USE_VERSION": "0.9.1"}

    refused = world.prompt(project, chosen)
    assert refused.path == []
    assert len(refused.hints) == 1 and "is not activated" in refused.hints[0], refused.hints
    assert world.started() == []

    if activate == "bin":
        # Consent for the tools only: enough for the version the user names, not for the one the lock names.
        world.grant(world.tool_source)
        world.new_shell()
        assert world.prompt(project, chosen) == Answer([_launchers(project)], [])
        world.new_shell()
        assert world.prompt(project).path == []
        assert world.started() == []


@pytest.mark.parametrize("activate", ["env", "bin", "none"])
def test_hook_takes_the_project_part(
    world: World, second_build: SecondBuild, activate: str, record_property: pytest.RecordProperty
) -> None:
    """The tools come from the version the project names; leaving the project restores the shell."""
    world.real_version(second_build)
    project = world.project("app", version=SECOND_VERSION, activate=activate)
    world.pull(project)

    # The same project as the installed OCX composes it.
    started = time.monotonic()
    own = world.prompt(project, {"OCX_USE_VERSION": "none"})
    own_seconds = time.monotonic() - started
    own_changes = world.changes()
    world.new_shell()

    started = time.monotonic()
    answer = world.prompt(project)
    seconds = time.monotonic() - started
    assert answer == own
    assert world.changes() == own_changes
    assert world.checkpointed
    expected = {"env": 1, "bin": 1, "none": 0}[activate]
    assert len(answer.path) == expected, answer
    if activate == "env":
        assert world.shell["PROJECT_VAR"] == "from the file"
        assert [version for version, _ in world.asked()] == [SECOND_VERSION]
        _, words = world.asked()[0]
        assert words[-3:] == ("json", "env", "--no-pull"), words
        record_property("hook_prompt_seconds_with_query", round(seconds, 3))
        record_property("hook_prompt_seconds_without_query", round(own_seconds, 3))
    else:
        assert world.started() == []

    outside = world.tmp / "outside"
    outside.mkdir()
    left = world.prompt(outside)
    assert left.path == [] and "PROJECT_VAR" not in world.shell, world.shell


@pytest.mark.parametrize("chosen", ["lock", "variable"])
def test_hook_hints_once_without_a_request(world: World, chosen: str) -> None:
    """A version that is not installed gives one hint, and the prompt asks nobody for it."""
    program, _ = write_stand_in(world.tmp / "stand-in-0.9.2", version="0.9.2")
    missing = world.image.publish("0.9.2", program_files(program))
    world.versions = {**world.versions, "0.9.2": missing}
    project = world.project("app", version="0.9.2" if chosen == "lock" else "0.8.3", activate="env")
    world.pull(project)
    variable = {} if chosen == "lock" else {"OCX_USE_VERSION": f"0.9.2@{missing.digest}"}

    with socket.create_server(("127.0.0.1", 0)) as listener:
        listener.setblocking(False)
        proxy = f"http://127.0.0.1:{listener.getsockname()[1]}"
        watched = {name: proxy for name in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy")}
        watched |= {"NO_PROXY": "", "no_proxy": ""}
        answer = world.prompt(project, variable | watched)
        assert answer.path == [] and "PROJECT_VAR" not in world.shell, answer
        assert len(answer.hints) == 1, answer.hints
        assert "0.9.2" in answer.hints[0] and "is not installed; run `ocx pull` here" in answer.hints[0]
        assert world.checkpointed
        assert world.prompt(project, variable | watched).hints == []
        with pytest.raises(BlockingIOError):
            listener.accept()

        # The listener does hear a command that downloads. It never answers, so the command is ended.
        download = subprocess.Popen(
            [world.ocx.binary, "package", "pull", world.image.ref(missing.digest)],
            env={**world.ocx.env, **watched, "OCX_USE_VERSION": "none"},
            cwd=project,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            listener.settimeout(PROCESS_LIMIT_SECONDS)
            listener.accept()[0].close()
        finally:
            download.kill()
            download.wait()
    assert world.started() == []


def test_hook_hints_once_when_the_version_hangs(world: World) -> None:
    """A version that does not answer is ended with what it started, and the prompt goes on."""
    control = world.reporting_version("0.9.3")
    (control / "hang").touch()
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)

    started = time.monotonic()
    answer = world.prompt(project)
    seconds = time.monotonic() - started
    assert 5 <= seconds < 10, seconds
    assert answer.path == [] and "PROJECT_VAR" not in world.shell, answer
    assert len(answer.hints) == 1 and "reported no tools" in answer.hints[0], answer.hints
    assert world.checkpointed, "the shell does not run the hook again until something watched changes"
    for pid in (control / "pids").read_text().split():
        assert wait_gone(int(pid), 1), f"{pid} was left behind"
    assert world.prompt(project).hints == []


def test_a_new_shell_does_not_ask_a_version_without_an_answer_twice(world: World) -> None:
    """The first prompt prints nothing and the second gives the hint, without the wait for a second query."""
    control = world.reporting_version("0.9.3")
    (control / "report").write_text("no report", encoding="utf-8")
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)

    assert world.next_prompt(project).hints == []
    assert not world.checkpointed, "the hint is still owed"
    asked = world.asked()
    assert len(asked) == 1, asked

    hints = world.next_prompt(project).hints
    assert len(hints) == 1 and "cannot be read" in hints[0], hints
    assert world.checkpointed
    assert world.next_prompt(project).hints == []
    assert world.asked() == asked


def test_a_version_without_its_program_names_the_way_out(world: World) -> None:
    """No pull mends a damaged package, so the hint says how the installed OCX takes over."""
    project = world.project("app", activate="env")
    world.pull(project)
    break_program(install_version(world.ocx, world.image.ref(world.versions["0.8.3"].digest)), "missing")

    answer = world.prompt(project)
    assert answer.path == [] and "PROJECT_VAR" not in world.shell, answer
    assert len(answer.hints) == 1 and "cannot start OCX 0.8.3" in answer.hints[0], answer.hints
    assert answer.hints[0].endswith("; OCX_USE_VERSION=none runs the installed OCX instead"), answer.hints

    answer = world.prompt(project, {"OCX_USE_VERSION": "none"})
    assert answer.hints == [] and world.shell["PROJECT_VAR"] == "from the file", answer

    answer = world.prompt(project)
    assert len(answer.hints) == 1 and "PROJECT_VAR" not in world.shell, "what the prompt before applied is removed"


def test_report_of_a_version_is_applied(world: World) -> None:
    """The version is asked in the environment of the prompt, so a home that is not the default one reaches it."""
    control = world.reporting_version("0.9.3")
    _report(control, ("FROM_REPORT", "yes"), ("OCX_HOME", "/elsewhere"), (_STATE, "forged"))
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)

    answer = world.prompt(project)
    assert answer.hints == []
    assert world.shell["FROM_REPORT"] == "yes"
    assert world.shell.get("OCX_HOME") is None and world.shell[_STATE] != "forged", world.shell
    home, marker = (control / "asked").read_text().splitlines()
    assert home == str(world.ocx.ocx_home)
    digest = world.versions["0.9.3"].digest
    assert marker.split(" ")[:4] == ["1", "0.7.0", "locked", digest], marker


def test_the_version_is_asked_offline_for_each_selected_group(world: World) -> None:
    """Every later OCX has to answer this command line, so it is pinned argument for argument."""
    control = world.reporting_version("0.9.3")
    _report(control)
    body = f'[tools]\ntool = "{world.tool}"\n\n[group.extra.tools]\nother = "{world.tool}"\n'
    project = world.tmp / "app"
    write_project(world.ocx, project, use_version="0.9.3", lock_self=world.lock_self("0.9.3"), body=body)
    world.pull(project)
    opened = run_limited(
        [world.ocx.binary, "shell", "-g", "default", "-g", "extra"],
        stdin="import os\nprint(os.environ['__OCX_ENV_STATE'])\n",
        env={**world.ocx.env, "OCX_USE_VERSION": "none", "SHELL": sys.executable},
        cwd=project,
    )
    assert opened.returncode == 0, opened.stderr
    world.shell[_STATE] = opened.stdout.strip()

    assert world.prompt(project).hints == []
    assert (control / "arguments").read_text(encoding="utf-8").splitlines() == [
        "--offline",
        "--project",
        str(project / "ocx.toml"),
        "--format",
        "json",
        "env",
        "--no-pull",
        "-g",
        "default",
        "-g",
        "extra",
    ]


def test_a_stale_lock_of_another_version_asks_for_a_new_lock(world: World, second_build: SecondBuild) -> None:
    """The version that is asked refuses a lock that no longer matches ``ocx.toml``; a pull would not mend it."""
    world.real_version(second_build)
    project = world.project("app", version=SECOND_VERSION, activate="env")
    world.pull(project)
    manifest = project / "ocx.toml"
    manifest.write_text(manifest.read_text(encoding="utf-8") + 'other = "ocx.sh/acme/other:1"\n', encoding="utf-8")

    answer = world.prompt(project)
    assert answer.path == [], answer
    assert len(answer.hints) == 1 and "reported no tools" in answer.hints[0], answer.hints
    assert answer.hints[0].endswith("run `ocx lock` here"), answer.hints


def test_a_refusal_that_a_new_lock_cannot_mend_names_env(
    world: World, second_build: SecondBuild, unique_repo: str, tmp_path: Path
) -> None:
    """Two tools with one entry point: the lock matches, so ``ocx lock`` would change nothing."""
    tools = [
        make_package_with_entrypoints(world.ocx, f"{unique_repo}_{name}", tmp_path, entrypoints=["both"]).fq
        for name in ("a", "b")
    ]
    world.real_version(second_build)
    project = world.tmp / "app"
    body = f'activate = "env"\n\n[tools]\na = "{tools[0]}"\nb = "{tools[1]}"\n'
    write_project(world.ocx, project, use_version=SECOND_VERSION, lock_self=world.lock_self(SECOND_VERSION), body=body)
    world.setup("shell", "allow", cwd=project)

    answer = world.prompt(project)
    assert answer.path == [], answer
    assert len(answer.hints) == 1 and "reported no tools" in answer.hints[0], answer.hints
    assert answer.hints[0].endswith("run `ocx env` here"), answer.hints
    # Nothing changed, so the hint is not said twice and the version is not asked again.
    asked = world.asked()
    assert world.prompt(project) == Answer([], [])
    assert world.asked() == asked


@pytest.mark.parametrize(
    ("printed", "command"),
    [
        ('{"error": {"detail": "lock_stale", "later": 1}, "later": []}', "ocx lock"),
        ('{"error": {"detail": "a_later_slug"}}', "ocx env"),
        ("not a document", "ocx env"),
        ("", "ocx env"),
    ],
    ids=["stale", "another-detail", "no-json", "nothing"],
)
def test_the_error_document_of_a_version_picks_the_advice(world: World, printed: str, command: str) -> None:
    control = world.reporting_version("0.9.3")
    (control / "report").write_text(printed, encoding="utf-8")
    (control / "exit").write_text("65", encoding="utf-8")
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)

    answer = world.prompt(project)
    assert len(answer.hints) == 1 and answer.hints[0].endswith(f"run `{command}` here"), answer.hints


def test_lock_changed_during_the_query(world: World) -> None:
    """A report about a lock that is gone is dropped, and the next prompt looks at the new one."""
    control = world.reporting_version("0.9.3")
    _report(control, ("FROM_REPORT", "yes"))
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)
    lock = project / "ocx.lock"
    consented = lock.read_bytes()
    newer = control / "newer.lock"
    newer.write_bytes(consented.replace(world.lock_self("0.9.3").encode(), world.lock_self("0.9.1").encode()))
    assert newer.read_bytes() != consented
    (control / "swap").write_text(f"{newer}\n{lock}\n")
    manifest = project / "ocx.toml"

    # A shell that takes code writes its stamp in the same code, so a dropped answer must clear it there too.
    bash = run_limited(
        [world.ocx.binary, "self", "activate", "--reconcile", "--shell=bash"],
        env={**world.ocx.env, **world.log.env},
        cwd=project,
    )
    assert bash.returncode == 0, bash.stderr
    assert "FROM_REPORT" not in bash.stdout, bash.stdout
    stamps = [line for line in bash.stdout.splitlines() if line.startswith("__ocx_pwd=")]
    assert stamps == ["__ocx_pwd=''"], bash.stdout

    lock.write_bytes(consented)
    answer = world.prompt(project)
    assert answer == Answer([], []), answer
    assert "FROM_REPORT" not in world.shell
    assert not world.checkpointed

    (control / "swap").unlink()
    manifest.write_text(manifest.read_text(encoding="utf-8").replace('"0.9.3"', '"0.9.1"'), "utf-8")
    after = world.prompt(project)
    assert after.path == [] and len(after.hints) == 1 and "which has no consent" in after.hints[0], after
    assert world.checkpointed


def test_record_of_another_version_at_the_prompt(world: World) -> None:
    """The number in the lock is checked against the record before anything of that version starts."""
    published = world.versions["0.8.3"]
    world.versions = {**world.versions, "0.7.5": published}
    project = world.project("app", version="0.7.5", activate="env")
    world.pull(project)
    write_record(world.ocx.ocx_home, published.digest, published.leaf, "0.6.8")

    answer = world.prompt(project)
    assert answer.path == [] and "PROJECT_VAR" not in world.shell, answer
    assert len(answer.hints) == 1, answer.hints
    assert "ocx.lock says OCX 0.7.5, but its digest is OCX 0.6.8" in answer.hints[0], answer.hints
    assert world.started() == []


def test_project_changed_during_the_query(world: World) -> None:
    """A change of a watched file while the version is asked leaves the shell to run the hook again."""
    control = world.reporting_version("0.9.3")
    _report(control, ("FROM_REPORT", "yes"))
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)
    manifest = project / "ocx.toml"
    newer = control / "newer.toml"
    newer.write_bytes(manifest.read_bytes() + b"# edited\n")
    (control / "swap").write_text(f"{newer}\n{manifest}\n")

    world.prompt(project)
    assert not world.checkpointed

    (control / "swap").unlink()
    world.prompt(project)
    assert world.checkpointed


def test_hook_does_not_ask_a_hanging_version_twice(world: World) -> None:
    """A query that failed is kept with the fingerprint, so moving about in the project costs nothing."""
    control = world.reporting_version("0.9.3")
    (control / "hang").touch()
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)
    (project / "sub").mkdir()
    first = world.prompt(project)
    assert len(first.hints) == 1 and "reported no tools" in first.hints[0], first.hints
    asked = control / "asked"

    for directory in (project / "sub", project):
        asked.unlink(missing_ok=True)
        answer = world.prompt(directory)
        assert not asked.exists(), f"asked again in {directory}"
        assert answer.hints == [], answer.hints

    manifest = project / "ocx.toml"
    manifest.write_bytes(manifest.read_bytes() + b"# edited\n")
    world.prompt(project)
    assert asked.exists(), "a change asks again"


_STOPS = (
    [pytest.param(signal.CTRL_BREAK_EVENT, id="break")]
    if sys.platform == "win32"
    else [pytest.param(signal.SIGINT, id="int"), pytest.param(signal.SIGTERM, id="term")]
)


@pytest.mark.parametrize("number", _STOPS)
def test_signal_to_the_hook_ends_the_version_it_asks(world: World, number: signal.Signals) -> None:
    """Ctrl-C at a prompt that waits leaves nothing running.

    On Windows OCX watches no signal: Ctrl-Break ends the console group by default, and the job the rest.
    """
    control = world.reporting_version("0.9.3")
    (control / "hang").touch()
    project = world.project("app", version="0.9.3", activate="env")
    world.pull(project)
    pids = control / "pids"
    command = [world.ocx.binary, *_PROMPT, f"--shell-pid={os.getpid()}"]

    # A background test runner ignores SIGINT, and OCX leaves an ignored signal ignored; a caught one starts default.
    previous = None if sys.platform == "win32" else signal.signal(number, lambda *_: None)
    left: list[int] = []
    try:
        with limited(command, env={**world.ocx.env, **world.log.env}, cwd=project, stderr=subprocess.DEVNULL) as hook:
            deadline = time.monotonic() + PROCESS_LIMIT_SECONDS
            while not (pids.exists() and len(left := [int(pid) for pid in pids.read_text().split()]) == 2):
                assert time.monotonic() < deadline, "the version was not asked"
                time.sleep(0.02)
            started = time.monotonic()
            hook.send_signal(number)
            out, _ = hook.communicate()
            assert time.monotonic() - started < 3, "the hook waited for its time limit"
            for pid in left:
                assert wait_gone(pid, 1), f"{pid} was left behind"
    finally:
        if previous is not None:
            signal.signal(number, previous)
        for pid in left:
            if not wait_gone(pid, 0):
                os.kill(pid, getattr(signal, "SIGKILL", signal.SIGTERM))
    # On Windows the hook is ended before it prints a plan.
    assert out or sys.platform == "win32"
    if out:
        plan = json.loads(out)
        assert all(entry["key"] != _CHECKPOINT or not entry["value"] for entry in plan["sets"]), "the next prompt asks again"


def test_default_of_a_reported_package_stays(world: World, second_build: SecondBuild, unique_repo: str) -> None:
    """A ``default`` variable is settled against the shell without what the hook itself wrote."""
    world.real_version(second_build)
    projects = {}
    for name in ("a", "b"):
        package = make_package(
            world.ocx,
            f"{unique_repo}-{name}",
            "1.0.0",
            world.tmp,
            env=[{"key": "FROM_DEFAULT", "type": "default", "value": name, "visibility": "public"}],
        )
        projects[name] = world.project(name, version=SECOND_VERSION, activate="env", tool=package.fq)
        world.pull(projects[name])
    (projects["a"] / "sub").mkdir()

    seen = []
    for directory in (projects["a"], projects["a"] / "sub", projects["a"], projects["b"], projects["a"]):
        world.prompt(directory)
        seen.append(world.shell.get("FROM_DEFAULT"))
    assert seen == ["a", "a", "a", "b", "a"]

    world.shell["FROM_DEFAULT"] = "mine"
    world.prompt(projects["b"])
    assert world.shell["FROM_DEFAULT"] == "mine"
