"""What the emitted shell hook prints for a project it cannot activate, and when it notices a fix.

Each scenario is one shell process: the shell-start stream is evaluated, then ``__ocx_prompt_hook``
runs once per prompt, with a marker on both streams between prompts so every prompt's output is
read on its own. Nushell has no such function, so it runs the real ``env.nu`` on a pty.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from uuid import uuid4

import pytest

import shell_matrix as matrix
from src.helpers import make_package
from src.runner import OcxRunner
from src.use_version import self_table

pytestmark = [
    pytest.mark.skipif(
        sys.platform == "win32",
        reason="the prompt rows drive POSIX-family shells and a pty; the Windows leg is not part of this module.",
    ),
    pytest.mark.command("shell_state", "self_group/activate"),
]

_CANDIDATE_REL = (
    Path("symlinks") / "ocx.sh" / "ocx" / "cli" / "current" / "content" / "bin" / "ocx"
)
_POSIX = ("bash", "zsh")
_MARK = "@@MARK@@"
_OLD = 1_600_000_000
# A state in the format ocx 0.6.5 and older wrote, which this ocx cannot read.
_LEGACY_STATE = "1.legacy-state"
_STOOD_DOWN = ("stopped updating this shell", "unset __OCX_ENV_STATE")
# A platform no host of this module runs.
_FOREIGN_PLATFORM = "windows/arm64"


# ---------------------------------------------------------------------------
# Arena
# ---------------------------------------------------------------------------


@dataclass
class Arena:
    """One test's private ``$OCX_HOME``, user config directory and project root."""

    ocx: OcxRunner
    home: Path
    ocx_home: Path
    xdg: Path
    scripts: Path
    projects: Path
    candidate: Path

    def env(self, shell_abs: str = "/bin/sh", **extra: str) -> dict[str, str]:
        return matrix.clean_env(
            self.home,
            shell_abs,
            ocx_home=self.ocx_home,
            XDG_CONFIG_HOME=str(self.xdg),
            # A basetemp inside a checkout must not let the walk reach that checkout's own ocx.toml.
            OCX_CEILING_PATH=str(self.projects),
            OCX_DEFAULT_REGISTRY=self.ocx.registry,
            OCX_INSECURE_REGISTRIES=self.ocx.registry,
            **extra,
        )

    def run(self, cwd: Path, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(self.candidate), *args],
            cwd=cwd,
            env=self.env(),
            capture_output=True,
            text=True,
            check=False,
        )

    def lock(self, project: Path, *flags: str) -> None:
        result = self.run(project, "lock", *flags)
        assert result.returncode == 0, (
            f"ocx lock must succeed for the fixture:\n{result.stderr}"
        )

    def setup(self, shell_abs: str = "/bin/sh") -> None:
        """``ocx self setup``, which writes the shims ``ocx shell state`` and nushell look for."""
        result = subprocess.run(
            [str(self.candidate), "--offline", "self", "setup"],
            env=self.env(SHELL=shell_abs),
            capture_output=True,
            text=True,
            check=False,
        )
        assert result.returncode == 0, f"self setup must succeed:\n{result.stderr}"

    def user_config(self) -> Path:
        """The user's ``config.toml``, in a directory that exists. macOS ignores ``XDG_CONFIG_HOME``."""
        base = (
            self.home / "Library" / "Application Support"
            if sys.platform == "darwin"
            else self.xdg
        )
        (base / "ocx").mkdir(parents=True, exist_ok=True)
        return base / "ocx" / "config.toml"

    def grant(self, project: Path) -> None:
        """A ``paths`` grant, which keeps a project consented while it has no lock."""
        self.user_config().write_text(f'[shell.consent]\npaths = ["{project}"]\n')


@pytest.fixture
def arena(ocx: OcxRunner, tmp_path: Path) -> Arena:
    root = tmp_path.resolve()
    ocx_home = Path(ocx.env["OCX_HOME"]).resolve()
    candidate = ocx_home / _CANDIDATE_REL
    matrix.seed_binary(ocx.binary, candidate)
    for name in ("shell-home", "xdg", "scripts", "projects"):
        (root / name).mkdir()
    return Arena(
        ocx=ocx,
        home=root / "shell-home",
        ocx_home=ocx_home,
        xdg=root / "xdg",
        scripts=root / "scripts",
        projects=root / "projects",
        candidate=candidate,
    )


# ---------------------------------------------------------------------------
# Projects and the states they can be in
# ---------------------------------------------------------------------------


def _env_project(arena: Arena, name: str, var: str = "WPN_VAR") -> Path:
    """A locked, consented ``[env]``-only project that sets ``var`` and one ``PATH`` entry."""
    project = arena.projects / name
    (project / "bin").mkdir(parents=True)
    matrix.write_project(
        project, f'{var} = "on"\nPATH = {{ type = "path", value = "bin" }}\n'
    )
    arena.lock(project)
    return project


def _tool_project(
    arena: Arena, tmp_path: Path, names: tuple[str, ...] = ("shfmt",)
) -> tuple[Path, list[tuple[str, str]]]:
    """A locked, consented project whose tools ``names`` were never installed.

    Returns the project and, per tool, its full reference and the name of its binary.
    """
    token = uuid4().hex[:8]
    tools: list[tuple[str, str]] = []
    for name in names:
        binary = f"wpn{name}{token}"
        staging = tmp_path / name
        staging.mkdir()
        package = make_package(
            arena.ocx,
            f"t_{token}_{name}",
            "1.0.0",
            staging,
            cascade=False,
            bins=[binary],
        )
        tools.append((package.fq, binary))
    project = arena.projects / f"tool-{token}"
    declared = "".join(
        f'{name} = "{reference}"\n' for name, (reference, _) in zip(names, tools)
    )
    matrix.write_project(project, 'WPN_VAR = "on"', tools_block=f"[tools]\n{declared}")
    arena.lock(project, "--no-pull")
    return project, tools


def _drop_host_build(project: Path) -> None:
    """Rename the locked tool's platform, so the lock has no build for this host."""
    lock = project / "ocx.lock"
    text, renamed = re.subn(
        r'(?m)^"[^"\n]+"(?= = "sha256:)', f'"{_FOREIGN_PLATFORM}"', lock.read_text()
    )
    assert renamed == 1, (
        f"the lock must hold one platform to rename:\n{lock.read_text()}"
    )
    lock.write_text(text)


def _break_lock(project: Path) -> None:
    """Declare a tool the lock does not know, which makes the lock stale."""
    config = project / "ocx.toml"
    config.write_text(
        f'[tools]\nghost = "example.invalid/ghost:1"\n{config.read_text()}'
    )


@dataclass(frozen=True)
class State:
    """One project state and the stable parts of the line it owes (none for a healthy project)."""

    name: str
    expected: tuple[str, ...]


_STATES = (
    State("healthy", ()),
    State("stale_lock", ("ocx.lock",)),
    State("missing_lock", ("ocx.lock",)),
    State("not_consented", ("is not activated",)),
    State("no_host_build", ("shfmt",)),
    State("not_installed", ("shfmt is not installed; run `ocx pull`",)),
    State("skipped_on_platform", ()),
    State("release_not_installed", ("ocx 99.0.0 is not installed; run `ocx pull`",)),
    State("broken_ocx_toml", ("ocx.toml",)),
    State("broken_user_config", ("config.toml",)),
)
_BY_NAME = {state.name: state for state in _STATES}


def _project_in(arena: Arena, tmp_path: Path, state: str) -> Path:
    """Build a project in ``state``. ``broken_user_config`` also breaks the user's ``config.toml``."""
    if state == "no_host_build":
        project = _tool_project(arena, tmp_path)[0]
        _drop_host_build(project)
        return project
    if state == "not_installed":
        return _tool_project(arena, tmp_path)[0]
    if state == "skipped_on_platform":
        project, [(reference, _)] = _tool_project(arena, tmp_path)
        config = project / "ocx.toml"
        skipped = f'{{ package = "{reference}", platforms = ["{_FOREIGN_PLATFORM}"] }}'
        config.write_text(config.read_text().replace(f'"{reference}"', skipped))
        arena.lock(project, "--no-pull")
        return project
    project = _env_project(arena, state)
    if state == "stale_lock":
        _break_lock(project)
    elif state == "missing_lock":
        (project / "ocx.lock").unlink()
        arena.grant(project)
    elif state == "release_not_installed":
        config, lock = project / "ocx.toml", project / "ocx.lock"
        config.write_text(f'use-version = "99.0.0"\n{config.read_text()}')
        table = self_table("99.0.0", "99.0.0", f"sha256:{'1' * 64}")
        lock.write_text(f"{lock.read_text()}\n{table}")
        arena.grant(project)
    elif state == "not_consented":
        clone = arena.projects / "clone"
        shutil.copytree(project, clone)
        return clone
    elif state == "broken_ocx_toml":
        (project / "ocx.toml").write_text("[env\n")
    elif state == "broken_user_config":
        arena.user_config().write_text("[shell\n")
    return project


# ---------------------------------------------------------------------------
# One shell process, N prompts
# ---------------------------------------------------------------------------


def _require(shell: str) -> str:
    resolved = matrix.which_arm(shell)
    if resolved is None:
        binary = matrix.ARMS[shell].binary
        assert not matrix.missing_arm_is_fatal(shell), (
            f"{binary} must be installed here"
        )
        pytest.skip(
            f"{binary} is not installed on this host (shutil.which returned None)"
        )
    return resolved


def _startup(shell: str) -> str:
    return (
        f'eval "$("$__ocx_exe" --offline self activate --shell={shell} --hook --interactive '
        '--shell-pid $$ --no-completion)"\n'
        "typeset -f __ocx_prompt_hook >/dev/null || echo NOHOOK"
    )


_PROMPT = "__ocx_prompt_hook"
# The gate compares mtimes, which the kernel advances in ticks: a write in the tick of the last prompt is unseen.
# bash before 5 (macOS ships 3.2) may compare whole seconds only. Zsh has no BASH_VERSINFO.
_TICK = 'if [ "${BASH_VERSINFO:-5}" -lt 5 ]; then sleep 1.1; else sleep 0.05; fi'


def _mark() -> str:
    """End one step: the same marker on both streams."""
    return f"printf '%s\\n' '{_MARK}'; printf '%s\\n' '{_MARK}' >&2"


@dataclass
class Run:
    """A finished shell session, split at its markers."""

    result: subprocess.CompletedProcess[str]

    def out(self, step: int) -> str:
        return self._chunk(self.result.stdout, step)

    def err(self, step: int) -> list[str]:
        return [
            line
            for line in self._chunk(self.result.stderr, step).splitlines()
            if line.strip()
        ]

    def _chunk(self, stream: str, step: int) -> str:
        chunks = stream.split(f"{_MARK}\n")
        assert step < len(chunks) - 1, f"the session never reached step {step}:\n{self}"
        return chunks[step]

    def probe(self, label: str) -> str:
        found = matrix.probes(self.result.stdout)
        assert label in found, f"probe {label!r} never printed:\n{self}"
        return found[label]

    def __str__(self) -> str:
        return f"rc={self.result.returncode}\nstdout:\n{self.result.stdout}\nstderr:\n{self.result.stderr}"


def _session(
    shell: str, arena: Arena, steps: list[list[str]], *, cwd: Path, **extra: str
) -> Run:
    """Run the shell start, then ``steps``; a marker ends each step, and step 0 includes the start."""
    shell_abs = _require(shell)
    body = [matrix.header(shell, arena.candidate), _startup(shell)]
    for step in steps:
        body += [*step, _mark()]
    result = matrix.run_script(
        shell,
        shell_abs,
        "\n".join(body),
        cwd=cwd,
        env=arena.env(shell_abs, **extra),
        script_dir=arena.scripts,
    )
    run = Run(result)
    assert result.returncode == 0, f"the session must exit 0:\n{run}"
    assert "NOHOOK" not in result.stdout, (
        f"the shell start must register the hook:\n{run}"
    )
    return run


def _assert_silent(run: Run, step: int) -> None:
    assert run.out(step) == "", f"step {step} must print nothing on stdout:\n{run}"
    assert run.err(step) == [], f"step {step} must print nothing on stderr:\n{run}"


def _assert_one_line(run: Run, step: int, expected: tuple[str, ...]) -> str:
    lines = run.err(step)
    assert len(lines) == 1, (
        f"step {step} must print exactly one line, got {lines!r}:\n{run}"
    )
    assert lines[0].startswith("ocx: "), f"the line must start with `ocx: `:\n{run}"
    for part in expected:
        assert part in lines[0], f"the line must contain {part!r}:\n{run}"
    return lines[0]


# ---------------------------------------------------------------------------
# Quiet start, one line at the second prompt
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("state", [state.name for state in _STATES])
@pytest.mark.parametrize("shell", _POSIX)
def test_a_new_terminal_is_silent_and_says_why_once_at_the_second_prompt(
    shell: str, state: str, arena: Arena, tmp_path: Path
) -> None:
    """Nothing through the first prompt, the reason exactly once at the second, nothing at the third."""
    expected = _BY_NAME[state].expected
    project = _project_in(arena, tmp_path, state)

    run = _session(
        shell,
        arena,
        [[_PROMPT], [_PROMPT], [_PROMPT, matrix.probe(shell, "var", "WPN_VAR")]],
        cwd=project,
    )

    _assert_silent(run, 0)
    if expected:
        _assert_one_line(run, 1, expected)
    else:
        _assert_silent(run, 1)
    assert run.err(2) == [], f"the third prompt must print nothing:\n{run}"
    if state in ("healthy", "not_installed"):
        assert run.probe("var") == "on", (
            f"the project's environment must be applied:\n{run}"
        )


@pytest.mark.parametrize("shell", _POSIX)
def test_an_inherited_unreadable_state_is_silent_until_the_second_prompt(
    shell: str, arena: Arena
) -> None:
    """ocx#910: a terminal started by another ocx version says so once, at the second prompt, and keeps the value."""
    run = _session(
        shell,
        arena,
        [[_PROMPT], [_PROMPT], [_PROMPT, matrix.probe(shell, "state", matrix.CARRIER)]],
        cwd=arena.projects,
        **{matrix.CARRIER: _LEGACY_STATE},
    )

    _assert_silent(run, 0)
    _assert_one_line(run, 1, _STOOD_DOWN)
    assert run.err(2) == [], f"the third prompt must print nothing:\n{run}"
    assert run.probe("state") == _LEGACY_STATE, (
        f"an unreadable state is never written over:\n{run}"
    )


@pytest.mark.parametrize("shell", _POSIX)
def test_a_state_that_turns_unreadable_after_the_first_prompt_says_so_at_once(
    shell: str, arena: Arena
) -> None:
    """Only the first prompt holds the line; later it prints at the very next prompt, once."""
    run = _session(
        shell,
        arena,
        [
            [_PROMPT],
            [
                f"export {matrix.CARRIER}={_LEGACY_STATE}",
                matrix.cd_to(shell, arena.home),
                _PROMPT,
            ],
            [_PROMPT],
        ],
        cwd=arena.projects,
    )

    _assert_silent(run, 0)
    _assert_one_line(run, 1, _STOOD_DOWN)
    _assert_silent(run, 2)


@pytest.mark.parametrize(
    "state", [state.name for state in _STATES if state.name != "broken_user_config"]
)
@pytest.mark.parametrize("shell", _POSIX)
def test_a_later_cd_into_a_project_says_why_at_once(
    shell: str, state: str, arena: Arena, tmp_path: Path
) -> None:
    """After the first prompt, entering the same state prints at the very next prompt, once."""
    expected = _BY_NAME[state].expected
    project = _project_in(arena, tmp_path, state)
    outside = arena.projects / "outside"
    outside.mkdir()

    run = _session(
        shell,
        arena,
        [
            [_PROMPT],
            [matrix.cd_to(shell, project), _PROMPT],
            [_PROMPT, matrix.probe(shell, "var", "WPN_VAR")],
        ],
        cwd=outside,
    )

    _assert_silent(run, 0)
    if expected:
        matching = [
            line for line in run.err(1) if all(part in line for part in expected)
        ]
        assert len(matching) == 1, f"entering must print the line once:\n{run}"
        assert matching[0].startswith("ocx: "), str(run)
    assert run.err(2) == [], f"the next prompt must print nothing:\n{run}"
    if state in ("healthy", "not_installed"):
        assert run.probe("var") == "on", (
            f"the project's environment must be applied:\n{run}"
        )


@pytest.mark.parametrize("shell", _POSIX)
def test_a_project_that_stays_broken_prints_nothing_more_when_its_files_change(
    shell: str, arena: Arena
) -> None:
    """A rewrite that leaves the same problem runs the hook again and prints nothing."""
    project = _project_in(arena, arena.projects, "stale_lock")
    config = matrix.quote(shell, str(project / "ocx.toml"))
    log = _counting_wrapper(arena)
    count = f"printf '@@%s@@%s\\n' {{}} \"$(wc -l < {matrix.quote(shell, str(log))})\""

    run = _session(
        shell,
        arena,
        [
            [_PROMPT],
            [_PROMPT, count.format("before")],
            [
                _TICK,
                f"printf '# edited\\n' >> {config}",
                _PROMPT,
                count.format("edited"),
            ],
            [_PROMPT],
        ],
        cwd=project,
    )

    _assert_silent(run, 0)
    _assert_one_line(run, 1, ("ocx.lock",))
    assert int(run.probe("edited")) > int(run.probe("before")), (
        f"the edit must run the hook's ocx:\n{run}"
    )
    # The probes above are on stdout, so only stderr must stay empty at the edit step.
    assert run.err(2) == [], f"the same problem must not print again:\n{run}"
    _assert_silent(run, 3)


@pytest.mark.parametrize("shell", _POSIX)
def test_a_project_broken_again_after_a_fix_says_so_again(
    shell: str, arena: Arena
) -> None:
    """The line is owed each time the project becomes broken, not once per shell."""
    project = _env_project(arena, "alpha", "WPN_A")
    good = arena.scripts / "good.toml"
    shutil.copy(project / "ocx.toml", good)
    shutil.copy(project / "ocx.toml", arena.scripts / "ocx.toml")
    _break_lock(arena.scripts)
    broken = matrix.quote(shell, str(arena.scripts / "ocx.toml"))

    run = _session(
        shell,
        arena,
        [
            [_PROMPT],
            [_TICK, f"cp {broken} ocx.toml", _PROMPT],
            [_TICK, f"cp {matrix.quote(shell, str(good))} ocx.toml", _PROMPT],
            [_TICK, f"cp {broken} ocx.toml", _PROMPT],
            [_PROMPT],
        ],
        cwd=project,
    )

    _assert_one_line(run, 1, ("ocx.lock",))
    assert not any("ocx.lock" in line for line in run.err(2)), str(run)
    _assert_one_line(run, 3, ("ocx.lock",))
    assert run.err(4) == [], str(run)


@pytest.mark.parametrize("shell", _POSIX)
def test_leaving_a_broken_project_before_the_second_prompt_prints_nothing_about_it(
    shell: str, arena: Arena
) -> None:
    """A line held at the first prompt is dropped when the shell has left that project."""
    project = _project_in(arena, arena.projects, "stale_lock")
    outside = arena.projects / "outside"
    outside.mkdir()

    run = _session(
        shell,
        arena,
        [[_PROMPT], [matrix.cd_to(shell, outside), _PROMPT], [_PROMPT]],
        cwd=project,
    )

    for step in range(3):
        _assert_silent(run, step)


# ---------------------------------------------------------------------------
# Which tools stay
# ---------------------------------------------------------------------------


def _global_tier(arena: Arena) -> None:
    matrix.write_project(arena.ocx_home, 'WPN_GLOBAL = "g"')


def _probes(shell: str, prefix: str) -> list[str]:
    return [
        matrix.probe(shell, f"{prefix}.a", "WPN_A"),
        matrix.probe(shell, f"{prefix}.global", "WPN_GLOBAL"),
        matrix.probe(shell, f"{prefix}.path", "PATH"),
    ]


@pytest.mark.parametrize(
    "broken",
    ["stale_lock", "no_host_build", "broken_ocx_toml", "release_not_installed"],
)
@pytest.mark.parametrize("shell", _POSIX)
def test_entering_a_broken_project_removes_the_previous_projects_tools(
    shell: str, broken: str, arena: Arena, tmp_path: Path
) -> None:
    """The previous project's variable and ``PATH`` entry go, the global tier stays, one line prints."""
    _global_tier(arena)
    alpha = _env_project(arena, "alpha", "WPN_A")
    bravo = _project_in(arena, tmp_path, broken)

    run = _session(
        shell,
        arena,
        [
            [_PROMPT, *_probes(shell, "in")],
            [matrix.cd_to(shell, bravo), _PROMPT, *_probes(shell, "out")],
            [_PROMPT],
        ],
        cwd=alpha,
    )

    assert run.probe("in.a") == "on", f"alpha must apply first:\n{run}"
    assert str(alpha / "bin") in matrix.path_segments(run.probe("in.path")), str(run)
    if broken == "release_not_installed":
        # This one is composed without tools, so the line about what was removed prints too.
        expected = _BY_NAME[broken].expected[0]
        assert sum(expected in line for line in run.err(1)) == 1, str(run)
    else:
        _assert_one_line(run, 1, _BY_NAME[broken].expected)
    assert run.probe("out.a") == matrix.ABSENT, (
        f"alpha's variable must be removed:\n{run}"
    )
    assert str(alpha / "bin") not in matrix.path_segments(run.probe("out.path")), str(
        run
    )
    assert run.probe("out.global") == "g", f"the global tier must stay:\n{run}"
    assert run.err(2) == [], str(run)


def _healthy_and_broken_with_old_files(arena: Arena) -> tuple[Path, Path]:
    """Two projects, the second with a stale lock, every watched file older than any shell."""
    alpha = _env_project(arena, "alpha", "WPN_A")
    bravo = _project_in(arena, arena.projects, "stale_lock")
    for project in (alpha, bravo):
        for name in ("ocx.toml", "ocx.lock"):
            os.utime(project / name, (_OLD, _OLD))
    return alpha, bravo


@pytest.mark.parametrize("shell", _POSIX)
def test_going_back_from_a_broken_project_applies_the_previous_one_at_once(
    shell: str, arena: Arena
) -> None:
    """With no file changed, the ``cd`` back restores the variable and ``PATH`` entry at that prompt."""
    alpha, bravo = _healthy_and_broken_with_old_files(arena)

    run = _session(
        shell,
        arena,
        [
            [_PROMPT, _PROMPT, *_probes(shell, "in")],
            [matrix.cd_to(shell, bravo), _PROMPT, *_probes(shell, "out")],
            [matrix.cd_to(shell, alpha), _PROMPT, *_probes(shell, "back")],
        ],
        cwd=alpha,
    )

    assert run.probe("in.a") == "on", f"alpha must apply first:\n{run}"
    _assert_one_line(run, 1, ("ocx.lock",))
    assert run.probe("out.a") == matrix.ABSENT, str(run)
    assert run.probe("back.a") == "on", f"alpha must be active again:\n{run}"
    assert str(alpha / "bin") in matrix.path_segments(run.probe("back.path")), str(run)


def test_nushell_going_back_from_a_broken_project_applies_the_previous_one_at_once(
    arena: Arena,
) -> None:
    """The same round trip through the real ``env.nu``."""
    shell_abs = _require("nushell")
    arena.setup(shell_abs)
    alpha, bravo = _healthy_and_broken_with_old_files(arena)

    def probes(prefix: str) -> list[str]:
        return [
            matrix.probe("nushell", f"{prefix}.a", "WPN_A"),
            matrix.probe("nushell", f"{prefix}.path", "PATH"),
        ]

    output = _nushell_session(
        shell_abs,
        arena,
        [
            *probes("in"),
            matrix.cd_to("nushell", bravo),
            *probes("out"),
            matrix.cd_to("nushell", alpha),
            *probes("back"),
        ],
        cwd=alpha,
    )

    found = matrix.probes(output)
    assert found.get("in.a") == "on", f"alpha must apply first:\n{output}"
    assert found.get("out.a") == matrix.ABSENT, output
    assert found.get("back.a") == "on", f"alpha must be active again:\n{output}"
    assert str(alpha / "bin") in matrix.path_segments(found["back.path"]), output


@pytest.mark.parametrize("shell", _POSIX)
def test_a_broken_user_config_keeps_the_applied_environment(
    shell: str, arena: Arena
) -> None:
    """One line names ``config.toml``; the project's and the global tier's variables stay."""
    _global_tier(arena)
    alpha = _env_project(arena, "alpha", "WPN_A")
    config = matrix.quote(shell, str(arena.user_config()))

    run = _session(
        shell,
        arena,
        [
            [_PROMPT, _PROMPT],
            [
                _TICK,
                f"printf '[shell\\n' > {config}",
                _PROMPT,
                *_probes(shell, "after"),
            ],
            [_PROMPT],
        ],
        cwd=alpha,
    )

    _assert_one_line(run, 1, ("config.toml",))
    assert run.probe("after.a") == "on", f"the project must stay:\n{run}"
    assert run.probe("after.global") == "g", f"the global tier must stay:\n{run}"
    assert run.err(2) == [], str(run)


@pytest.mark.parametrize("shell", _POSIX)
def test_a_project_broken_while_you_are_in_it_keeps_its_tools(
    shell: str, arena: Arena
) -> None:
    """The same project breaking keeps the environment from before and prints one line."""
    _global_tier(arena)
    alpha = _env_project(arena, "alpha", "WPN_A")
    broken = arena.scripts / "broken.toml"
    shutil.copy(alpha / "ocx.toml", arena.scripts / "ocx.toml")
    _break_lock(arena.scripts)
    (arena.scripts / "ocx.toml").rename(broken)

    run = _session(
        shell,
        arena,
        [
            [_PROMPT],
            [
                _TICK,
                f"cp {matrix.quote(shell, str(broken))} ocx.toml",
                _PROMPT,
                *_probes(shell, "after"),
            ],
            [_PROMPT],
        ],
        cwd=alpha,
    )

    _assert_one_line(run, 1, ("ocx.lock",))
    assert run.probe("after.a") == "on", f"the environment must be kept:\n{run}"
    assert str(alpha / "bin") in matrix.path_segments(run.probe("after.path")), str(run)
    assert run.probe("after.global") == "g", str(run)
    assert run.err(2) == [], str(run)


def test_a_pinned_shell_keeps_its_tools_whatever_breaks(arena: Arena) -> None:
    """Inside ``ocx shell``, breaking the pinned project or entering a broken one removes nothing."""
    shell_abs = _require("bash")
    alpha = _env_project(arena, "alpha", "WPN_A")
    bravo = _project_in(arena, arena.projects, "stale_lock")
    script = "\n".join(
        [
            matrix.header("bash", arena.candidate),
            _startup("bash"),
            _PROMPT,
            matrix.probe("bash", "in", "WPN_A"),
            _mark(),
            _TICK,
            f"printf '[env\\n' > {matrix.quote('bash', str(alpha / 'ocx.toml'))}",
            _PROMPT,
            matrix.probe("bash", "broken", "WPN_A"),
            _mark(),
            matrix.cd_to("bash", bravo),
            _PROMPT,
            matrix.probe("bash", "elsewhere", "WPN_A"),
            _mark(),
        ]
    )
    result = subprocess.run(
        [str(arena.candidate), "--offline", "shell"],
        cwd=alpha,
        env=arena.env(shell_abs, SHELL=shell_abs),
        input=script,
        capture_output=True,
        text=True,
        check=False,
        timeout=120,
    )
    run = Run(result)
    assert result.returncode == 0, str(run)
    assert "NOHOOK" not in result.stdout, f"the hook must be registered:\n{run}"
    # The line is the proof that the hook ran after the break.
    _assert_one_line(run, 1, ("ocx.toml",))
    for label in ("in", "broken", "elsewhere"):
        assert run.probe(label) == "on", f"{label}: a pinned layer is kept:\n{run}"


# ---------------------------------------------------------------------------
# Noticing a fix
# ---------------------------------------------------------------------------


def _counting_wrapper(arena: Arena) -> Path:
    """Put a script where the hook's ocx is, which logs one line per run and execs the real binary."""
    log = arena.scripts / "ocx-runs.log"
    log.touch()
    arena.candidate.unlink()
    arena.candidate.write_text(
        f'#!/bin/sh\nprintf \'run\\n\' >> "{log}"\nexec "{arena.ocx.binary}" "$@"\n'
    )
    arena.candidate.chmod(0o755)
    return log


@pytest.mark.parametrize("shell", _POSIX)
def test_a_lock_moved_into_place_with_an_old_mtime_is_noticed_and_only_once(
    shell: str, arena: Arena
) -> None:
    """The next prompt applies the project; the prompt after it runs no ocx."""
    project = _env_project(arena, "alpha")
    away = arena.scripts / "ocx.lock.away"
    (project / "ocx.lock").rename(away)
    os.utime(away, (_OLD, _OLD))
    log = _counting_wrapper(arena)
    count = f"printf '@@%s@@%s\\n' {{}} \"$(wc -l < {matrix.quote(shell, str(log))})\""

    run = _session(
        shell,
        arena,
        [
            [
                _PROMPT,
                _PROMPT,
                matrix.probe(shell, "before", "WPN_VAR"),
                count.format("n0"),
            ],
            [
                f"mv {matrix.quote(shell, str(away))} ocx.lock",
                _PROMPT,
                matrix.probe(shell, "after", "WPN_VAR"),
                count.format("n1"),
            ],
            [_PROMPT, count.format("n2")],
        ],
        cwd=project,
    )

    assert run.probe("before") == matrix.ABSENT, (
        f"without a lock nothing applies:\n{run}"
    )
    assert run.probe("after") == "on", f"the next prompt must notice the lock:\n{run}"
    assert int(run.probe("n1")) > int(run.probe("n0")), (
        f"the wrapper must see the hook's ocx:\n{run}"
    )
    assert int(run.probe("n2")) == int(run.probe("n1")), (
        f"the prompt after it must run no ocx:\n{run}"
    )


@pytest.mark.parametrize("shell", _POSIX)
def test_a_healthy_project_recovers_when_its_lock_is_moved_away_and_back(
    shell: str, arena: Arena
) -> None:
    """Moving the lock back with its old mtime is noticed at the next prompt."""
    project = _env_project(arena, "alpha")
    os.utime(project / "ocx.lock", (_OLD, _OLD))
    away = matrix.quote(shell, str(arena.scripts / "ocx.lock.away"))

    run = _session(
        shell,
        arena,
        [
            [_PROMPT, matrix.probe(shell, "start", "WPN_VAR")],
            [f"mv ocx.lock {away}", _PROMPT, matrix.probe(shell, "away", "WPN_VAR")],
            [_PROMPT],
            [f"mv {away} ocx.lock", _PROMPT, matrix.probe(shell, "back", "WPN_VAR")],
        ],
        cwd=project,
    )

    assert run.probe("start") == "on", str(run)
    assert run.probe("away") == matrix.ABSENT, (
        f"without its lock the project is not active:\n{run}"
    )
    assert sum("is not activated" in line for line in run.err(1)) == 1, (
        f"leaving must say why, once:\n{run}"
    )
    assert run.probe("back") == "on", f"the project must be active again:\n{run}"
    assert not any("is not activated" in line for line in run.err(3)), (
        f"no refusal once the lock is back:\n{run}"
    )


@pytest.mark.parametrize("shell", _POSIX)
def test_a_refused_project_notices_its_lock_coming_back_with_an_old_mtime(
    shell: str, arena: Arena
) -> None:
    """A refusal watches the files as they are now: the returning lock runs ocx once, then no more."""
    project = _env_project(arena, "alpha")
    arena.grant(project)
    for name in ("ocx.lock", "ocx.toml"):
        os.utime(project / name, (_OLD, _OLD))
    away = matrix.quote(shell, str(arena.scripts / "ocx.lock.away"))
    log = _counting_wrapper(arena)
    count = f"printf '@@%s@@%s\\n' {{}} \"$(wc -l < {matrix.quote(shell, str(log))})\""

    run = _session(
        shell,
        arena,
        [
            [_PROMPT],
            [f"mv ocx.lock {away}", _PROMPT],
            [_PROMPT, count.format("refused")],
            [f"mv {away} ocx.lock", _PROMPT, count.format("back")],
            [_PROMPT, count.format("settled")],
        ],
        cwd=project,
    )

    _assert_one_line(run, 1, ("ocx.lock",))
    assert int(run.probe("back")) == int(run.probe("refused")) + 1, (
        f"the returning lock must run ocx once:\n{run}"
    )
    assert int(run.probe("settled")) == int(run.probe("back")), (
        f"the prompt after it must run no ocx:\n{run}"
    )


@pytest.mark.parametrize("shell", _POSIX)
def test_an_install_from_another_process_is_noticed_at_the_next_prompt(
    shell: str, arena: Arena, tmp_path: Path
) -> None:
    """Each ``ocx package install`` of a missing tool puts it on ``PATH`` at the next prompt.

    The second install is noticed by a stamp that already exists and only gets newer.
    """
    project, tools = _tool_project(arena, tmp_path, ("shfmt", "jq"))

    def found(label: str) -> list[str]:
        return [
            f"printf '@@%s@@%s\\n' {label}.{index} \"$(command -v {binary} || echo none)\""
            for index, (_, binary) in enumerate(tools)
        ]

    def install(reference: str) -> str:
        return f'"$__ocx_exe" package install {matrix.quote(shell, reference)} >/dev/null 2>&1 || echo INSTALLFAILED'

    run = _session(
        shell,
        arena,
        [
            [_PROMPT, _PROMPT, *found("none")],
            [_TICK, install(tools[0][0]), _PROMPT, *found("one")],
            [_TICK, install(tools[1][0]), _PROMPT, *found("two")],
        ],
        cwd=project,
    )

    assert "INSTALLFAILED" not in run.result.stdout, str(run)
    missing = [
        [run.probe(f"{label}.{index}") == "none" for index in (0, 1)]
        for label in ("none", "one", "two")
    ]
    assert missing == [[True, True], [False, True], [False, False]], (
        f"which tools were missing per step: {missing}\n{run}"
    )


# ---------------------------------------------------------------------------
# Nushell, through the real env.nu
# ---------------------------------------------------------------------------


def _nushell_session(
    shell_abs: str,
    arena: Arena,
    lines: list[str],
    *,
    cwd: Path,
    then: str = "",
    fed_mark: str = "",
    **extra: str,
) -> str:
    """Load the real ``env.nu`` (and run ``then``) before the first prompt, then feed ``lines``."""
    load = f"source {matrix.quote('nushell', str(arena.ocx_home / 'env.nu'))}{then}"
    return matrix.pty_session(
        [shell_abs, "--no-config-file", "--execute", load],
        lines,
        cwd=cwd,
        env=arena.env(shell_abs, TERM="dumb", **extra),
        timeout=90,
        controlling_tty=True,
        fed_mark=fed_mark,
    )


def test_nushell_applies_a_project_entered_before_the_first_prompt(
    arena: Arena,
) -> None:
    """A ``cd`` between loading ``env.nu`` and the first prompt is applied for the first command."""
    shell_abs = _require("nushell")
    arena.setup(shell_abs)
    project = _env_project(arena, "alpha", "WPN_A")

    output = _nushell_session(
        shell_abs,
        arena,
        [matrix.probe("nushell", "var", "WPN_A")],
        cwd=arena.projects,
        then=f"; {matrix.cd_to('nushell', project)}",
    )

    assert matrix.probes(output).get("var") == "on", (
        f"the first command must see the project:\n{output}"
    )


def test_nushell_is_silent_for_a_broken_project_entered_before_the_first_prompt(
    arena: Arena,
) -> None:
    """A startup ``cd`` into a project that cannot compose says so at the second drawn prompt, not the first."""
    shell_abs = _require("nushell")
    arena.setup(shell_abs)
    project = _project_in(arena, arena.projects, "stale_lock")
    mark = "@@FED@@"

    output = _nushell_session(
        shell_abs,
        arena,
        ["print one", "print two", "print three"],
        cwd=arena.ocx_home,
        then=f"; {matrix.cd_to('nushell', project)}",
        fed_mark=mark,
    )

    chunks = output.split(mark)
    assert len(chunks) >= 4, f"every line must have been fed:\n{output}"
    counts = [chunk.count("ocx: ") for chunk in chunks[:3]]
    assert counts == [0, 1, 0], f"lines per drawn prompt were {counts}:\n{output}"


@pytest.mark.parametrize("state", [state.name for state in _STATES])
def test_nushell_is_silent_until_the_second_drawn_prompt(
    state: str, arena: Arena, tmp_path: Path
) -> None:
    """Nothing up to the first drawn prompt, the reason once at the second, nothing at the third."""
    shell_abs = _require("nushell")
    expected = _BY_NAME[state].expected
    arena.setup(shell_abs)
    project = _project_in(arena, tmp_path, state)
    mark = "@@FED@@"

    output = _nushell_session(
        shell_abs,
        arena,
        ["print one", "print two", matrix.probe("nushell", "var", "WPN_VAR")],
        cwd=project,
        fed_mark=mark,
    )

    # Chunk 0 ends at the first drawn prompt; chunk 1 holds the first command and the second prompt.
    chunks = output.split(mark)
    assert len(chunks) >= 4, f"every line must have been fed:\n{output}"
    counts = [chunk.count("ocx: ") for chunk in chunks[:3]]
    assert counts == [0, 1 if expected else 0, 0], (
        f"lines per drawn prompt were {counts}:\n{output}"
    )
    for part in expected:
        assert part in chunks[1], f"the line must contain {part!r}:\n{output}"
    if state in ("healthy", "not_installed"):
        assert matrix.probes(output).get("var") == "on", (
            f"the environment must be applied:\n{output}"
        )


@pytest.mark.parametrize("cd_before_the_first_prompt", [False, True])
def test_nushell_with_an_inherited_unreadable_state_is_silent_until_the_second_drawn_prompt(
    cd_before_the_first_prompt: bool, arena: Arena
) -> None:
    """ocx#910 on nushell, also when ``config.nu`` changes directory and the hook runs twice before it draws."""
    shell_abs = _require("nushell")
    arena.setup(shell_abs)
    mark = "@@FED@@"

    output = _nushell_session(
        shell_abs,
        arena,
        ["print one", "print two", matrix.probe("nushell", "state", matrix.CARRIER)],
        cwd=arena.projects,
        then=f"; {matrix.cd_to('nushell', arena.home)}"
        if cd_before_the_first_prompt
        else "",
        fed_mark=mark,
        **{matrix.CARRIER: _LEGACY_STATE},
    )

    chunks = output.split(mark)
    assert len(chunks) >= 4, f"every line must have been fed:\n{output}"
    counts = [chunk.count("ocx: ") for chunk in chunks[:3]]
    assert counts == [0, 1, 0], f"lines per drawn prompt were {counts}:\n{output}"
    for part in _STOOD_DOWN:
        assert part in chunks[1], f"the line must contain {part!r}:\n{output}"
    assert matrix.probes(output).get("state") == _LEGACY_STATE, (
        f"an unreadable state is never written over:\n{output}"
    )


def test_nushell_shows_no_raw_ocx_error_at_a_prompt(arena: Arena) -> None:
    """A reconcile that fails prints nothing, as in every other shell; the next ``ocx`` command says why."""
    shell_abs = _require("nushell")
    arena.setup(shell_abs)

    output = _nushell_session(
        shell_abs,
        arena,
        ["print one", "print two", "^ocx version"],
        cwd=arena.projects,
        fed_mark="@@FED@@",
        OCX_NO_MODIFY_PATH="zz",
    )

    chunks = output.split("@@FED@@")
    assert len(chunks) >= 4, f"every line must have been fed:\n{output}"
    counts = [chunk.count("OCX_NO_MODIFY_PATH") for chunk in chunks[:3]]
    assert counts == [0, 0, 0], f"errors per drawn prompt were {counts}:\n{output}"
    assert "OCX_NO_MODIFY_PATH" in chunks[3], (
        f"the fixture must break ocx, or the silence proves nothing:\n{output}"
    )


# ---------------------------------------------------------------------------
# Elvish, through the real env.elv
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("first_command", ["echo one", "ocx version"])
def test_elvish_with_an_inherited_unreadable_state_is_silent_until_the_second_prompt(
    first_command: str, arena: Arena
) -> None:
    """ocx#910 on elvish, whose ``ocx`` wrapper clears the recorded directory between the two prompts.

    The values name a parent shell, as in an elvish started from one: they must not count as this shell's own.
    """
    shell_abs = _require("elvish")
    arena.setup(shell_abs)
    rc = arena.scripts / "rc.elv"
    rc.write_text(
        f"eval (slurp < {matrix.quote('elvish', str(arena.ocx_home / 'env.elv'))})\n"
    )
    mark = "@@FED@@"

    output = matrix.pty_session(
        [shell_abs, "-rc", str(rc)],
        [
            first_command,
            "echo two",
            "echo three",
            matrix.probe("elvish", "state", matrix.CARRIER),
        ],
        cwd=arena.projects,
        env=arena.env(
            shell_abs,
            TERM="dumb",
            __OCX_ENV_STOOD_DOWN="held 1",
            __OCX_ENV_PWD=f"1 {arena.projects}   ",
            **{matrix.CARRIER: _LEGACY_STATE},
        ),
        timeout=60,
        fed_mark=mark,
    )

    chunks = output.split(mark)
    assert len(chunks) >= 5, f"every line must have been fed:\n{output}"
    counts = [chunk.count(_STOOD_DOWN[0]) for chunk in chunks[:4]]
    assert counts == [0, 1, 0, 0], f"lines per prompt were {counts}:\n{output}"
    assert matrix.probes(output).get("state") == _LEGACY_STATE, (
        f"an unreadable state is never written over:\n{output}"
    )


# ---------------------------------------------------------------------------
# `ocx shell state`
# ---------------------------------------------------------------------------


def _tree(root: Path) -> set[str]:
    return {
        os.path.relpath(os.path.join(directory, name), root)
        for directory, directories, files in os.walk(root)
        for name in (*directories, *files)
    }


@pytest.mark.parametrize(
    "state", ["stale_lock", "missing_lock", "no_host_build", "not_installed"]
)
def test_shell_state_gives_the_prompts_reason_and_writes_nothing(
    state: str, arena: Arena, tmp_path: Path
) -> None:
    """The JSON report carries the same words as the prompt and creates no file below ``$OCX_HOME``."""
    arena.setup()
    project = _project_in(arena, tmp_path, state)
    before = _tree(arena.ocx_home)

    report = matrix.shell_state(arena.candidate, project, arena.env())
    created = _tree(arena.ocx_home) - before
    assert not created, f"shell state must create nothing, got {sorted(created)}"

    run = _session("bash", arena, [[_PROMPT], [_PROMPT]], cwd=project)
    _assert_silent(run, 0)
    lines = run.err(1)
    assert len(lines) == 1, f"the prompt must give one reason to compare with:\n{run}"
    reason = lines[0].removeprefix("ocx: ")

    if state == "not_installed":
        messages = [note.get("message", "") for note in report.get("notes", [])]
        assert any(reason in message for message in messages), (
            f"no note says {reason!r}: {report}"
        )
    else:
        assert report.get("lock_refusal") == reason, (
            f"lock_refusal must be {reason!r}: {report}"
        )


def test_shell_state_text_after_leaving_for_a_broken_project(arena: Arena) -> None:
    """With the previous project's environment just applied, the broken project is reported as not active."""
    arena.setup()
    alpha = _env_project(arena, "alpha", "WPN_A")
    bravo = _project_in(arena, arena.projects, "stale_lock")
    state = '"$__ocx_exe" --offline shell state'

    run = _session(
        "bash", arena, [[_PROMPT], [matrix.cd_to("bash", bravo), state]], cwd=alpha
    )

    report = run.out(1)
    assert "active: no" in report, (
        f"another project's layer is not this one being active:\n{run}"
    )
    assert "ocx.lock is stale" in report, str(run)
    assert "ocx lock" in report, f"the fix must name `ocx lock`:\n{run}"


def test_shell_state_text_for_a_project_broken_in_place_says_the_environment_is_older(
    arena: Arena,
) -> None:
    """The kept environment is reported as being from before the change, with the reason."""
    arena.setup()
    alpha = _env_project(arena, "alpha", "WPN_A")

    run = _session(
        "bash",
        arena,
        [
            [_PROMPT],
            [
                "printf '[tools]\\nghost = \"example.invalid/ghost:1\"\\n[env]\\n' > ocx.toml",
                _PROMPT,
                '"$__ocx_exe" --offline shell state',
            ],
        ],
        cwd=alpha,
    )

    report = run.out(1)
    assert "ocx.lock is stale" in report, str(run)
    assert "before" in report, (
        f"the report must say the environment is from before the change:\n{run}"
    )


def test_shell_state_fix_for_a_missing_host_build_does_not_say_lock(
    arena: Arena, tmp_path: Path
) -> None:
    """Locking again cannot add a build, so the fix says to pick another version or remove the tool."""
    arena.setup()
    project = _project_in(arena, tmp_path, "no_host_build")

    result = arena.run(project, "--offline", "shell", "state")

    assert result.returncode == 0, result.stderr
    assert "active: no" in result.stdout, result.stdout
    assert "remove the tool" in result.stdout, result.stdout


@pytest.mark.parametrize("applied", [False, True], ids=["never_applied", "in_place"])
def test_shell_state_for_an_unparsable_ocx_toml_gives_the_parse_error(
    applied: bool, arena: Arena
) -> None:
    """Not active, or active from before the change; never "the next prompt applies it"."""
    arena.setup()
    project = _env_project(arena, "alpha", "WPN_A")
    broken = f"printf '[env\\n' > {matrix.quote('bash', str(project / 'ocx.toml'))}"
    state = '"$__ocx_exe" --offline shell state'
    before = [_PROMPT, _PROMPT] if applied else []

    run = _session(
        "bash",
        arena,
        [[*before], [_TICK, broken, _PROMPT, _PROMPT, state]],
        cwd=project,
    )

    report = run.out(1)
    assert "the next prompt applies it" not in report, str(run)
    assert "ocx.toml" in report and "unclosed table" in report, (
        f"the report must give the parse error:\n{run}"
    )
    if applied:
        assert "active: yes" in report and "before the change" in report, str(run)
    else:
        assert "active: no" in report, str(run)
