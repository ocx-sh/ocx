# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""All-shell matrix for the per-prompt environment reconciler (WP-14, tiers 2-3).

Extends the ``test_shell_activation.py`` idiom rather than inventing one: stdlib
+ pytest only, no ``src.runner``, no registry fixture, ``shutil.which`` skips,
and the same shell-zoo container. What it adds is the **reconciler**: what one
prompt does to a live environment when the project under the cursor changes.

Three tiers, each with an honest reach:

* **Tier 2 — evaluate the emitted snippet, all nine arms**
  (``sh, dash, ash, bash, zsh, fish, pwsh, nushell, elvish``). ``ocx self
  activate --reconcile --shell=X`` emits an evaluable stream for **every** arm,
  including the five that host no prompt hook, so a real interpreter can apply
  it and the result read back. This is where apply, retire, idempotency and
  cross-shell inheritance live.
* **Tier 3 — a real pty, a real prompt**, bash and pwsh (plus zsh where it is
  free). Only here does the hook itself fire, so only here can "the hook ran at
  all" be proved.
* **Tier 1 assertions on the emitted string** where a tier-2/3 failure would be
  a *silent wrong value* — the escaping rows.

**Nushell.** It has no string ``eval``, so ``ENV_NU``
(``crates/ocx_setup/src/shims.rs``) applies the ``--reconcile`` plan as JSON data
from a ``pre_prompt`` hook. The nushell arm therefore takes part in every
project-scope row: :func:`shell_matrix.prompt` runs the same plan call and the
applier the shipped ``env.nu`` carries, read out of the file the binary under
test writes, so a row exercises the shipped code and not a copy.

Registry hygiene: this module builds every fixture on disk and runs ocx
``--offline``. It touches none of the shared-registry fixtures, so it is safe to
run concurrently with another worktree's suite.
"""

from __future__ import annotations

import functools
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

import pytest

import shell_matrix as matrix

pytestmark = [
    pytest.mark.skipif(
        sys.platform == "win32",
        reason="the reconciler matrix drives POSIX-family / container shells; the Windows leg is WP-18.",
    ),
]

_OCX = matrix.ocx_binary()

pytestmark.append(
    pytest.mark.skipif(
        _OCX is None,
        reason="no ocx binary (set OCX_ACTIVATION_BINARY / OCX_COMMAND, or build test/bin/ocx).",
    )
)
pytestmark.append(pytest.mark.command("shell_state", "self_group/activate"))

# The install-layout path the offline bootstrap candidate lives at.
_CANDIDATE_REL = Path("symlinks") / "ocx.sh" / "ocx" / "cli" / "current" / "content" / "bin" / "ocx"

# Project-scope rows are parametrized over every arm that applies a reconcile
# plan, nushell included.
_PROJECT_SCOPE_SHELLS: tuple[str, ...] = (*matrix.SESSION_SHELLS, "nushell")

# A value with every character that has ever broken a shell escaper, including
# the live command-substitution attempt the `'`-injection fixture exists for.
_HOSTILE_SEGMENT = "/tmp/a';id;'b"
_HOSTILE_CONSTANT = "q'd \"dq\" `tick` $VAR \\slash %WINVAR% end"


# ---------------------------------------------------------------------------
# Arena — one isolated OCX home + project root per test
# ---------------------------------------------------------------------------


@dataclass
class Arena:
    """One test's private ``$HOME``, ``$OCX_HOME``, script dir and project root."""

    home: Path
    ocx_home: Path
    scripts: Path
    projects: Path
    ocx: Path

    def env(self, shell_abs: str = "/bin/sh", **extra: str) -> dict[str, str]:
        return matrix.clean_env(self.home, shell_abs, ocx_home=self.ocx_home, **extra)


@pytest.fixture
def arena(tmp_path: Path) -> Arena:
    """A clean install root with the ocx bootstrap candidate already seeded.

    Seeding the candidate is what makes ``ocx --offline self setup`` resolve
    ``already_present`` with no registry, and it puts the install bin directory
    on the reconciler's watch set — the member ``ocx self update`` moves.
    """
    home = tmp_path / "home"
    home.mkdir()
    ocx_home = home / ".ocx"
    candidate = ocx_home / _CANDIDATE_REL
    candidate.parent.mkdir(parents=True, exist_ok=True)
    matrix.seed_binary(_OCX, candidate)

    scripts = tmp_path / "scripts"
    scripts.mkdir()
    projects = tmp_path / "projects"
    projects.mkdir()
    return Arena(home=home, ocx_home=ocx_home, scripts=scripts, projects=projects, ocx=_OCX)


def _locked_project(arena: Arena, name: str, env_block: str) -> Path:
    """A project with a real ``ocx.lock`` — and therefore a real consent stamp.

    ``ocx lock`` is one of the commands on A-29's closed stamp-writer
    allowlist, so this is the acceptance-level spelling of "the user ran an ocx
    command here". It also produces the only lock whose ``declaration_hash``
    satisfies the composer's staleness gate.
    """
    project = arena.projects / name
    matrix.write_project(project, env_block)
    result = matrix.run_lock(arena.ocx, project, arena.env())
    assert result.returncode == 0, f"ocx lock must succeed for the fixture; stderr:\n{result.stderr}"
    assert (project / "ocx.lock").is_file(), "ocx lock must write ocx.lock"
    return project


def _second_prompt(arena: Arena, cwd: Path, env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    """Two prompts of one new shell: the first prints nothing, so a line due there comes with the second.

    ``stdout`` holds both streams, so an absence assertion covers both prompts.
    """
    first = matrix.reconcile(arena.ocx, "bash", cwd, env)
    assert first.returncode == 0, f"stderr:\n{first.stderr}"
    assert "ocx: " not in first.stdout, f"a first prompt prints nothing:\n{first.stdout}"
    carrier = re.search(rf"export {matrix.CARRIER}='([^']+)'", first.stdout)
    assert carrier, f"the first prompt records its state:\n{first.stdout}"
    second = matrix.reconcile(arena.ocx, "bash", cwd, env, carrier=carrier.group(1))
    second.stdout = first.stdout + second.stdout
    return second


def _clone_of(project: Path, destination: Path) -> Path:
    """Copy a locked project to a new directory — a fresh clone, with no stamp.

    The stamp is keyed on the canonical project directory, so the copy carries
    the lock and none of the consent. ``declaration_hash`` covers ``[tools]`` and
    ``[group.*]`` only, so the copied lock is still current for the copy.
    """
    shutil.copytree(project, destination)
    return destination


def _require(shell: str) -> str:
    """Absolute interpreter path for ``shell``, or skip naming what is missing.

    The skip is a failure wherever ``__OCX_TESTING_REQUIRE_LIVE_SHELLS`` names
    this arm — on an image that ships the interpreter, "skipped" and "passed"
    carry the same evidence and only the first is honest.
    """
    resolved = matrix.which_arm(shell)
    if resolved is None:
        binary = matrix.ARMS[shell].binary
        assert not matrix.missing_arm_is_fatal(shell), (
            f"{binary} is not installed, so this test asserted nothing — and "
            "__OCX_TESTING_REQUIRE_LIVE_SHELLS names it as an arm that must be live here"
        )
        pytest.skip(f"{binary} is not installed on this host (shutil.which returned None)")
    return resolved


def _self_setup(arena: Arena, shell_name: str = "bash") -> subprocess.CompletedProcess[str]:
    """Run ``ocx --offline self setup``, which writes every ``$OCX_HOME/env.*`` shim."""
    env = arena.env(shell_abs="/bin/sh")
    env["SHELL"] = f"/bin/{shell_name}"
    result = subprocess.run(
        [str(arena.ocx), "--offline", "self", "setup"],
        capture_output=True,
        check=False,
        text=True,
        env=env,
    )
    assert result.returncode == 0, f"self setup must succeed; stderr:\n{result.stderr}"
    return result


def _locate_prompt_tool(tool: str) -> str:
    """Resolve a third-party prompt framework, or skip naming what was probed.

    ``starship`` is a binary; ``oh-my-zsh`` and ``powerlevel10k`` are trees. Both
    forms are probed for real — a skip may only name a cause the test observed,
    and "not installed" is a claim about this image that has to be checked.
    """
    if tool == "starship":
        resolved = shutil.which("starship")
        if resolved is None:
            pytest.skip(
                "starship is not installed in this image (shutil.which('starship') is None) "
                "— WP-18 shell-zoo refresh"
            )
        return resolved
    candidates = {
        "oh-my-zsh": [Path.home() / ".oh-my-zsh", Path("/usr/share/oh-my-zsh")],
        "powerlevel10k": [
            Path.home() / "powerlevel10k",
            Path.home() / ".oh-my-zsh" / "custom" / "themes" / "powerlevel10k",
            Path("/usr/share/powerlevel10k"),
        ],
    }[tool]
    for candidate in candidates:
        if candidate.is_dir():
            return str(candidate)
    pytest.skip(
        f"{tool} is not installed in this image (none of {[str(c) for c in candidates]} is a directory) "
        "— WP-18 shell-zoo refresh"
    )
    raise AssertionError("unreachable: pytest.skip raises")


# ---------------------------------------------------------------------------
# Session driver — one shell process, N simulated prompts
# ---------------------------------------------------------------------------


def _session(
    shell: str,
    arena: Arena,
    fragments: list[str],
    *,
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
    name: str = "session",
) -> subprocess.CompletedProcess[str]:
    """Run ``fragments`` as one script in ``shell``, with ``__ocx_exe`` bound."""
    shell_abs = _require(shell)
    body = "\n".join([matrix.header(shell, arena.ocx), *fragments])
    return matrix.run_script(
        shell,
        shell_abs,
        body,
        cwd=cwd or arena.projects,
        env=env or arena.env(shell_abs),
        script_dir=arena.scripts,
        name=name,
    )


def _read(result: subprocess.CompletedProcess[str], label: str) -> str:
    """One probe's value, with the whole session in the failure message."""
    found = matrix.probes(result.stdout)
    assert label in found, (
        f"probe '{label}' never printed — the session did not reach it.\n"
        f"rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    return found[label]


@functools.cache
def _empty_assignment_terminal_state(shell: str) -> str:
    """How ``shell`` reads back a variable that was just assigned the empty string.

    Emptying a list key is one emitted assignment, but the *observable* result
    is the runtime's, not ocx's: PowerShell 7.4 on .NET 8 deletes an env var
    assigned ``''`` while 7.6 on .NET 10 keeps it set-but-empty, so the shell
    zoo and the developer host disagree about the same emitted plan. Hardcoding
    either spelling makes the assertion red on the other machine; asserting
    "either" would stop discriminating. So ask the interpreter that is actually
    about to run, with a probe that shares no code with the reconciler.

    Returns :data:`shell_matrix.ABSENT` or ``""`` — never a value, so an element
    that was merely shadowed instead of removed still reds.
    """
    shell_abs = _require(shell)
    with tempfile.TemporaryDirectory(prefix="wp14-semantics-") as scratch:
        probe = matrix.run_script(
            shell,
            shell_abs,
            "\n".join(
                [
                    matrix.set_var(shell, "WP14_SEMANTIC_PROBE", "seeded"),
                    matrix.set_var(shell, "WP14_SEMANTIC_PROBE", ""),
                    matrix.probe(shell, "emptied", "WP14_SEMANTIC_PROBE"),
                ]
            ),
            cwd=Path(scratch),
            env=matrix.clean_env(Path(scratch), shell_abs, ocx_home=Path(scratch) / "ocx-home"),
            script_dir=Path(scratch),
            name="empty-assignment",
        )
    observed = _read(probe, "emptied")
    assert observed in ("", matrix.ABSENT), (
        f"{shell}: the empty-assignment probe must read back as unset or empty, never a value; got {observed!r}"
    )
    return observed


# ---------------------------------------------------------------------------
# Tier 2 — lifecycle: enter, leave, switch
# ---------------------------------------------------------------------------

_ENV_BLOCK_A = (
    'WP14_CONST = "alpha"\n'
    'PATH = { type = "path", value = "binA" }\n'
    'CFLAGS = { type = "list", separator = " ", value = "-DPROJECT_A" }\n'
)
_ENV_BLOCK_B = (
    'WP14_CONST = "bravo"\n'
    'PATH = { type = "path", value = "binB" }\n'
)


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_entering_a_consented_project_applies_constant_path_and_list(shell: str, arena: Arena) -> None:
    """S-001 / C-013 / C-018 — one prompt inside a consented project applies all three kinds."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "const", "WP14_CONST"),
            matrix.probe(shell, "path", "PATH"),
            matrix.probe(shell, "list", "CFLAGS"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "const") == "alpha"
    assert _read(result, "list") == "-DPROJECT_A"
    segments = matrix.path_segments(_read(result, "path"))
    assert segments[0] == str(project / "binA"), (
        f"{shell}: the project's path entry must land at the front of PATH; got {segments[:3]}"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_leaving_a_project_reverts_its_constant_path_and_list(shell: str, arena: Arena) -> None:
    """S-002 / C-016 / C-017 — leaving reverts the project section and only it."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    outside = arena.projects / "outside"
    outside.mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "in.const", "WP14_CONST"),
            matrix.cd_to(shell, outside),
            matrix.prompt(shell),
            matrix.probe(shell, "out.const", "WP14_CONST"),
            matrix.probe(shell, "out.path", "PATH"),
            matrix.probe(shell, "out.list", "CFLAGS"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "in.const") == "alpha", "the fixture must actually apply before the revert is meaningful"
    assert _read(result, "out.const") == matrix.ABSENT, (
        f"{shell}: a constant with no prior must be unset on leave, never left applied"
    )
    assert str(project / "binA") not in matrix.path_segments(_read(result, "out.path")), (
        f"{shell}: the project's PATH element must be retired on leave"
    )
    # Shipped behaviour, asserted rather than assumed: `remove_list_element` is
    # `append_unique`'s inverse, so removing ocx's only contribution empties the
    # key rather than restoring a constant (C-016). How "emptied" *reads back*
    # is the host runtime's call, not the emitter's, so the expectation is
    # **observed from the running interpreter** instead of hardcoded per arm —
    # see `_empty_assignment_terminal_state`. Both spellings still red if the
    # element were merely shadowed rather than removed.
    expected_emptied_list = _empty_assignment_terminal_state(shell)
    assert _read(result, "out.list") == expected_emptied_list, (
        f"{shell}: the list contribution must be removed on leave; "
        f"expected {expected_emptied_list!r}, got {_read(result, 'out.list')!r}"
    )


def test_a_shell_started_by_exec_keeps_the_composed_path_and_is_not_reactivated(arena: Arena) -> None:
    """Refs #668 - `ocx exec` composes the child's env; the child's own rc must not replace it.

    An interactive child sources its rc, whose managed block runs `env.sh` and so
    `ocx self activate`, and its first prompt runs `--reconcile`. Neither carries a
    ledger, so both used to re-apply the global and default-set environment in front of
    what `exec` composed - `ocx exec -g lint -- zsh -ic 'command -v grim'` then found the
    global trampoline. Observed by `PATH` and by the reconcile stream, both of which need
    no registry: a project `[env]` path entry stands in for a group's tool link.
    """
    _self_setup(arena)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    other = _locked_project(arena, "bravo", _ENV_BLOCK_B)
    (other / "binB").mkdir()
    script = (
        'before="$PATH"; . "$OCX_HOME/env.sh"; '
        'echo "SAME=$([ "$before" = "$PATH" ] && echo yes || echo no)"; '
        'echo "PATH=$PATH"; '
        '"$OCX_TEST_BIN" self activate --reconcile --shell=bash > "$OCX_TEST_OUT" 2>/dev/null; '
        'echo "RECONCILE_NAMES_BINA=$(grep -c binA "$OCX_TEST_OUT")"; '
        'eval "$(cat "$OCX_TEST_OUT")"; '
        'echo "RECONCILE_PATH_SAME=$([ "$before" = "$PATH" ] && echo yes || echo no)"; '
        # A long-lived tree started under exec must still switch projects: only an inherited project stands aside.
        f'cd "{other}"; '
        '"$OCX_TEST_BIN" self activate --reconcile --shell=bash > "$OCX_TEST_OUT" 2>/dev/null; '
        'echo "OTHER_BYTES=$(wc -c < "$OCX_TEST_OUT")"; '
        'echo "OTHER_HAS_BINB=$(grep -c binB "$OCX_TEST_OUT")"'
    )
    env = arena.env("/bin/bash", OCX_TEST_BIN=str(arena.ocx), OCX_TEST_OUT=str(arena.scripts / "reconcile.out"))
    result = subprocess.run(
        [str(arena.ocx), "--offline", "exec", "--", "bash", "-c", script],
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=env,
    )
    assert result.returncode == 0, f"exec must succeed; stderr:\n{result.stderr}"
    lines = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    segments = matrix.path_segments(lines["PATH"])
    assert segments[0] == str(project / "binA"), (
        f"sourcing env.sh in the exec child must leave the composed PATH untouched; got {segments[:3]}"
    )
    assert lines["SAME"] == "yes", f"env.sh changed the composed PATH: {lines['PATH']}"
    assert lines["RECONCILE_NAMES_BINA"].strip() == "0", (
        "the first prompt's reconcile must not re-apply the project `exec` already composed"
    )
    assert lines["RECONCILE_PATH_SAME"] == "yes", "evaluating the first prompt's reconcile must leave the composed PATH untouched"
    assert int(lines["OTHER_BYTES"]) > 0 and int(lines["OTHER_HAS_BINB"]) > 0, (
        "a `cd` into another consented project from inside the exec tree must reconcile normally"
    )


def test_a_shell_started_by_exec_registers_the_hook_and_reconciles_after_a_cd(arena: Arena) -> None:
    """The login stream under exec changes no environment but still hooks the prompt.

    Without the hook a long-lived tree started under `ocx exec` (or bare `ocx shell`) never
    reconciles, so a `cd` into another project would leave its environment unapplied. The hook
    stays quiet inside the exec project and applies the other project's environment once the
    cwd leaves it.
    """
    _self_setup(arena)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    other = _locked_project(arena, "bravo", _ENV_BLOCK_B)
    (other / "binB").mkdir()
    script = (
        'before="$PATH"; '
        'eval "$("$OCX_TEST_BIN" self activate --shell=bash --hook)"; '
        'echo "STREAM_PATH_SAME=$([ "$before" = "$PATH" ] && echo yes || echo no)"; '
        'echo "HOOK=$(type -t __ocx_prompt_hook)"; '
        "__ocx_prompt_hook; "
        'echo "INSIDE_HAS_BINB=$(printf %s "$PATH" | grep -c binB)"; '
        f'cd "{other}"; '
        "__ocx_prompt_hook; "
        'echo "OUTSIDE_HAS_BINB=$(printf %s "$PATH" | grep -c binB)"'
    )
    env = arena.env("/bin/bash", OCX_TEST_BIN=str(arena.ocx))
    result = subprocess.run(
        [str(arena.ocx), "--offline", "exec", "--", "bash", "-c", script],
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=env,
    )
    assert result.returncode == 0, f"exec must succeed; stderr:\n{result.stderr}"
    lines = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    assert lines["STREAM_PATH_SAME"] == "yes", "the login stream under exec must not touch PATH"
    assert lines["HOOK"] == "function", f"the prompt hook must be registered under exec; got {result.stdout!r}"
    assert lines["INSIDE_HAS_BINB"].strip() == "0", "inside the exec project the hook applies nothing"
    assert int(lines["OUTSIDE_HAS_BINB"]) > 0, "a `cd` into another project must reconcile through the hook"


def test_returning_to_the_exec_project_undoes_the_environment_of_the_project_left(arena: Arena) -> None:
    """A -> B -> A under exec: B's `PATH` entries must not outlive the return to A.

    Inside the exec project the hook emits nothing, which is right only while the ledger is empty;
    once `cd` into B recorded B's environment, staying silent leaves it in front of A's pinned tools.
    """
    _self_setup(arena)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    other = _locked_project(arena, "bravo", _ENV_BLOCK_B)
    (other / "binB").mkdir()
    for directory in (project / "binA", other / "binB"):
        tool = directory / "pinned-tool"
        tool.write_text("#!/bin/sh\n")
        tool.chmod(0o755)
    script = (
        'eval "$("$OCX_TEST_BIN" self activate --shell=bash --hook)"; '
        f'cd "{other}"; '
        "__ocx_prompt_hook; "
        'echo "AWAY_HAS_BINB=$(printf %s "$PATH" | grep -c binB)"; '
        f'cd "{project}"; '
        "__ocx_prompt_hook; "
        'echo "BACK_HAS_BINB=$(printf %s "$PATH" | grep -c binB)"; '
        'echo "BACK_TOOL=$(command -v pinned-tool)"'
    )
    env = arena.env("/bin/bash", OCX_TEST_BIN=str(arena.ocx))
    result = subprocess.run(
        [str(arena.ocx), "--offline", "exec", "--", "bash", "-c", script],
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=env,
    )
    assert result.returncode == 0, f"exec must succeed; stderr:\n{result.stderr}"
    lines = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
    assert int(lines["AWAY_HAS_BINB"]) > 0, "the control: B's environment must apply after the `cd`"
    assert lines["BACK_HAS_BINB"].strip() == "0", f"B's PATH entries survived the return to A:\n{result.stdout}"
    assert lines["BACK_TOOL"] == str(project / "binA" / "pinned-tool"), "A's pinned tool must resolve again"


def test_ocx_no_project_reverts_the_recorded_scope_at_the_next_prompt(arena: Arena) -> None:
    """A-11 — `OCX_NO_PROJECT=1` is a deliberate instruction, not a failed probe, so the scope reverts.

    The rule the flag has to escape is the one A-11 exists for. The CWD is
    still inside the recorded project and its ``ocx.toml`` is still a regular
    file, so a walk that returned nothing did so for a reason the walk itself
    cannot report — and ``walk_is_indeterminate`` RETAINS. ``OCX_NO_PROJECT=1``
    makes the walk return nothing **on purpose**, which is why it is excluded
    outright ahead of both of those tests. Without that exclusion the
    instruction reads as a transient failure and the project scope is pinned
    for the life of the shell, with no gesture that clears it.

    Both other prompts are controls, and neither is decoration: the applying
    prompt proves there is a scope to revert, and the flagless second prompt
    proves "reverted" is not simply what a second prompt does.

    The flag is used across the suite as an isolation knob — a way to stop the
    CWD walk climbing to an ambient parent — but never against a carrier that
    already records a project scope, which is the only state in which the
    early return can be observed at all.
    """
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    applied = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    assert applied.returncode == 0, f"the applying prompt must succeed; stderr:\n{applied.stderr}"
    assert "WP14_CONST" in applied.stdout, (
        f"the fixture must actually apply, or every assertion below is vacuous:\n{applied.stdout}"
    )
    match = re.search(rf"export {matrix.CARRIER}='([^']+)'", applied.stdout)
    assert match, f"the applying prompt must set the carrier:\n{applied.stdout}"
    carrier = match.group(1)

    # Prompts 2 and 3 start where prompt 1 left the shell. Without that the
    # constant is already absent from the child env, the reconciler correctly
    # emits nothing for it, and the assertion below would be measuring the
    # fixture rather than the revert.
    applied_env = arena.env(WP14_CONST="alpha")

    retained = matrix.reconcile(arena.ocx, "bash", project, applied_env, carrier=carrier)
    assert retained.returncode == 0, f"stderr:\n{retained.stderr}"
    assert "unset WP14_CONST" not in retained.stdout, (
        f"a second prompt standing in the same project must not revert it:\n{retained.stdout}"
    )

    reverted = matrix.reconcile(
        arena.ocx, "bash", project, applied_env | {"OCX_NO_PROJECT": "1"}, carrier=carrier
    )
    assert reverted.returncode == 0, f"stderr:\n{reverted.stderr}"
    assert "unset WP14_CONST" in reverted.stdout, (
        f"`OCX_NO_PROJECT=1` must revert the recorded project scope, never retain it as an "
        f"indeterminate walk:\n{reverted.stdout}"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_switching_projects_reverts_a_and_applies_b_in_one_pass(shell: str, arena: Arena) -> None:
    """S-003 / C-018 — a direct A→B switch leaves no element of A behind."""
    alpha = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (alpha / "binA").mkdir()
    bravo = _locked_project(arena, "bravo", _ENV_BLOCK_B)
    (bravo / "binB").mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, alpha),
            matrix.prompt(shell),
            matrix.probe(shell, "a.const", "WP14_CONST"),
            matrix.cd_to(shell, bravo),
            matrix.prompt(shell),
            matrix.probe(shell, "b.const", "WP14_CONST"),
            matrix.probe(shell, "b.path", "PATH"),
            matrix.probe(shell, "b.list", "CFLAGS"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "a.const") == "alpha"
    assert _read(result, "b.const") == "bravo", f"{shell}: B's constant must win after the switch"
    segments = matrix.path_segments(_read(result, "b.path"))
    assert str(bravo / "binB") in segments, f"{shell}: B's path element must be applied"
    assert segments.count(str(alpha / "binA")) == 0, (
        f"{shell}: no element of A may survive the switch; PATH was {segments}"
    )
    assert "-DPROJECT_A" not in _read(result, "b.list"), (
        f"{shell}: A's list contribution must be retired even though B declares no CFLAGS; "
        f"got {_read(result, 'b.list')!r}"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_project_nested_inside_another_is_a_switch_not_a_push(shell: str, arena: Arena) -> None:
    """S-003 edge / C-018 — the walk returns the NEAREST ocx.toml, so nesting still switches."""
    outer = _locked_project(arena, "outer", _ENV_BLOCK_A)
    (outer / "binA").mkdir()
    inner = _locked_project(arena, "outer/inner", _ENV_BLOCK_B)
    (inner / "binB").mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, outer),
            matrix.prompt(shell),
            matrix.cd_to(shell, inner),
            matrix.prompt(shell),
            matrix.probe(shell, "const", "WP14_CONST"),
            matrix.probe(shell, "path", "PATH"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "const") == "bravo", f"{shell}: the nearest project must win"
    segments = matrix.path_segments(_read(result, "path"))
    assert segments.count(str(outer / "binA")) == 0, (
        f"{shell}: the outer project's element must be retired, not stacked under the inner one; got {segments}"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_first_prompt_of_a_new_shell_applies_without_a_carrier(shell: str, arena: Arena) -> None:
    """S-042 / C-046 — the carrier is unset by construction on the first prompt."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.probe(shell, "before", matrix.CARRIER),
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "after", matrix.CARRIER),
            matrix.probe(shell, "const", "WP14_CONST"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "before") == matrix.ABSENT, (
        f"{shell}: the carrier must be unset before the first prompt, or this test proves nothing"
    )
    assert _read(result, "after").startswith(f"{matrix.CARRIER_MAJOR}."), (
        f"{shell}: the first prompt must write a versioned carrier envelope"
    )
    assert _read(result, "const") == "alpha"


# ---------------------------------------------------------------------------
# Tier 2 — freshness in a live shell
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("shell", matrix.SESSION_SHELLS)
def test_a_lock_written_between_prompts_is_picked_up_in_the_same_shell(shell: str, arena: Arena) -> None:
    """S-004 (owner headline, tier-2 half) — `ocx add --global` lands at the next prompt.

    The mechanism is the watch set, not the command: `$OCX_HOME/ocx.lock` moving
    changes the fingerprint (C-019, C-020). Driven here with the **global**
    toolchain's own `[env]`, so the nushell arm can take part.
    """
    global_toml = arena.ocx_home / "ocx.toml"
    global_toml.write_text('[env]\nWP14_GLOBAL = "before"\n', encoding="utf-8")
    result = subprocess.run(
        [str(arena.ocx), "--offline", "--global", "lock"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
        cwd=str(arena.projects),
    )
    assert result.returncode == 0, f"global lock must succeed; stderr:\n{result.stderr}"

    outside = arena.projects / "outside"
    outside.mkdir()
    rewrite = f"{arena.ocx} --offline --global lock"
    session = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, outside),
            matrix.prompt(shell),
            matrix.probe(shell, "before", "WP14_GLOBAL"),
            _write_file_fragment(shell, global_toml, '[env]\nWP14_GLOBAL = "after"\n'),
            _run_fragment(shell, rewrite),
            matrix.prompt(shell),
            matrix.probe(shell, "after", "WP14_GLOBAL"),
        ],
    )
    assert session.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{session.stderr}"
    assert _read(session, "before") == "before"
    assert _read(session, "after") == "after", (
        f"{shell}: a global-toolchain change must be picked up at the NEXT PROMPT of the SAME shell"
    )


def _write_file_fragment(shell: str, path: Path, content: str) -> str:
    """Rewrite a file from inside the running shell, without a heredoc."""
    literal_path = matrix.quote(shell, str(path))
    literal_body = matrix.quote(shell, content)
    if shell == "pwsh":
        return f"Set-Content -LiteralPath {literal_path} -Value {literal_body} -NoNewline"
    if shell == "fish":
        return f"printf '%s' {literal_body} > {literal_path}"
    if shell == "elvish":
        return f"print {literal_body} > {literal_path}"
    if shell == "nushell":
        return f"{literal_body} | save --force {literal_path}"
    return f"printf '%s' {literal_body} > {literal_path}"


def _run_fragment(shell: str, command: str) -> str:
    """Run a shell-agnostic command line, discarding its output."""
    parts = command.split()
    literals = " ".join(matrix.quote(shell, part) for part in parts)
    if shell == "pwsh":
        return f"& {literals} | Out-Null"
    if shell == "elvish":
        return f"(external {matrix.quote(shell, parts[0])}) {' '.join(matrix.quote(shell, p) for p in parts[1:])} > /dev/null 2>&1"
    if shell == "nushell":
        return f"^{literals} out+err> /dev/null"
    if shell == "fish":
        return f"{literals} >/dev/null 2>&1"
    return f"{literals} >/dev/null 2>&1"


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_changed_env_value_resolves_at_the_next_prompt(shell: str, arena: Arena) -> None:
    """S-005 / S-009 — an `[env]`-only change (a branch switch that touches no lock) applies."""
    project = _locked_project(arena, "alpha", 'WP14_VERSION = "1.0.0"\n')

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "old", "WP14_VERSION"),
            _write_file_fragment(shell, project / "ocx.toml", '[env]\nWP14_VERSION = "2.0.0"\n'),
            matrix.prompt(shell),
            matrix.probe(shell, "new", "WP14_VERSION"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "old") == "1.0.0"
    assert _read(result, "new") == "2.0.0", (
        f"{shell}: `[env]` is in the watch set on its own authority — the lock never moved (C-019)"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_removed_env_entry_is_gone_not_shadowed(shell: str, arena: Arena) -> None:
    """S-007 / C-016 — the retirement rule: the element's count on PATH is ZERO.

    An apply-only reconciler passes "the new one is in front" vacuously; it
    cannot pass this.
    """
    project = _locked_project(
        arena,
        "alpha",
        'PATH = { type = "path", value = "doomed" }\nWP14_DOOMED = "yes"\n',
    )
    (project / "doomed").mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "before.path", "PATH"),
            _write_file_fragment(shell, project / "ocx.toml", "[env]\n"),
            matrix.prompt(shell),
            matrix.probe(shell, "after.path", "PATH"),
            matrix.probe(shell, "after.const", "WP14_DOOMED"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    doomed = str(project / "doomed")
    assert doomed in matrix.path_segments(_read(result, "before.path")), (
        "the element must be applied first, or its removal proves nothing"
    )
    assert matrix.path_segments(_read(result, "after.path")).count(doomed) == 0, (
        f"{shell}: a retired PATH element must be GONE, not shadowed"
    )
    assert _read(result, "after.const") == matrix.ABSENT


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_digest_change_leaves_zero_occurrences_of_the_old_segment(shell: str, arena: Arena) -> None:
    """S-010 — the named fault-injection row: `…/packages/<old>/bin` count must be 0.

    The two segments are **different strings**, so ``move_to_front`` cannot
    dedupe them: an additive repair leaves the stale one on PATH for the rest of
    the session and any later foreign prepend can put it back in front. The
    assertion is factored into :func:`_assert_stale_digest_retired` so its red
    state is demonstrable on an input this file controls — see
    ``test_the_digest_duplicate_assertion_reds_on_an_additive_path``.
    """
    old_digest = "sha256_" + "aa" * 8
    new_digest = "sha256_" + "bb" * 8
    packages = arena.ocx_home / "packages"
    (packages / old_digest / "bin").mkdir(parents=True)
    (packages / new_digest / "bin").mkdir(parents=True)

    project = _locked_project(
        arena,
        "alpha",
        f'PATH = {{ type = "path", value = "{packages / old_digest / "bin"}" }}\n',
    )

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "old.path", "PATH"),
            _write_file_fragment(
                shell,
                project / "ocx.toml",
                f'[env]\nPATH = {{ type = "path", value = "{packages / new_digest / "bin"}" }}\n',
            ),
            matrix.prompt(shell),
            matrix.probe(shell, "new.path", "PATH"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert str(packages / old_digest / "bin") in matrix.path_segments(_read(result, "old.path")), (
        "the old digest's bin dir must be applied first, or the count-zero assertion is vacuous"
    )
    _assert_stale_digest_retired(
        _read(result, "new.path"),
        old_segment=str(packages / old_digest / "bin"),
        new_segment=str(packages / new_digest / "bin"),
    )


def _assert_stale_digest_retired(path_value: str, *, old_segment: str, new_segment: str) -> None:
    """The S-010 assertion, factored out so both of its colours are demonstrable."""
    segments = matrix.path_segments(path_value)
    assert new_segment in segments, f"the new digest's bin dir must be on PATH; got {segments}"
    assert segments.count(old_segment) == 0, (
        f"the old digest's bin dir must appear ZERO times after the repair, not merely behind the new one; "
        f"found {segments.count(old_segment)} in {segments}"
    )


def test_the_digest_duplicate_assertion_reds_on_an_additive_path(arena: Arena) -> None:
    """The named fault injection (plan §7.6), realized at the level this WP owns.

    The Rust-side mutation is "make the list repair additive instead of
    subtractive". Its **observable** is a PATH that still carries the old
    segment. This feeds :func:`_assert_stale_digest_retired` both the subtractive
    output (green) and the additive one (red), on inputs constructed here, so the
    assertion is proved to discriminate rather than merely to have passed.
    """
    old_segment = "/ocx/packages/sha256_aaaa/bin"
    new_segment = "/ocx/packages/sha256_bbbb/bin"
    subtractive = os.pathsep.join([new_segment, "/usr/bin", "/bin"])
    additive = os.pathsep.join([new_segment, old_segment, "/usr/bin", "/bin"])

    # Green: the shipped subtractive repair.
    _assert_stale_digest_retired(subtractive, old_segment=old_segment, new_segment=new_segment)

    # Red: exactly what an additive repair produces. `move_to_front` cannot
    # dedupe two different strings, so the stale segment survives.
    with pytest.raises(AssertionError, match="ZERO times"):
        _assert_stale_digest_retired(additive, old_segment=old_segment, new_segment=new_segment)


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_branch_switch_that_deletes_a_locked_tool_retires_its_scope(shell: str, arena: Arena) -> None:
    """S-008 — a `git checkout` that rewrites `ocx.lock` retires in place, with no ocx command run."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    branch_lock = (project / "ocx.lock").read_text(encoding="utf-8")

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "before.path", "PATH"),
            # The "checkout": both watch-set members change, and no ocx command runs.
            _write_file_fragment(shell, project / "ocx.toml", "[env]\nWP14_CONST = \"branch\"\n"),
            _write_file_fragment(shell, project / "ocx.lock", branch_lock + "\n# branch\n"),
            matrix.prompt(shell),
            matrix.probe(shell, "after.path", "PATH"),
            matrix.probe(shell, "after.const", "WP14_CONST"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert str(project / "binA") in matrix.path_segments(_read(result, "before.path"))
    assert matrix.path_segments(_read(result, "after.path")).count(str(project / "binA")) == 0, (
        f"{shell}: the checked-out branch dropped the entry — it must be retired at the next prompt"
    )
    assert _read(result, "after.const") == "branch"


# ---------------------------------------------------------------------------
# Tier 2 — idempotency, growth, priors
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_five_prompts_in_one_project_leave_path_byte_identical(shell: str, arena: Arena) -> None:
    """S-039 — PATH does not grow across N prompts; the same snippet is idempotent."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    fragments = [matrix.cd_to(shell, project), matrix.prompt(shell), matrix.probe(shell, "p1", "PATH")]
    for index in range(2, 6):
        fragments += [matrix.prompt(shell), matrix.probe(shell, f"p{index}", "PATH")]

    result = _session(shell, arena, fragments)
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    values = [_read(result, f"p{index}") for index in range(1, 6)]
    assert str(project / "binA") in matrix.path_segments(values[0]), "the fixture must apply before growth can be measured"
    assert len(set(values)) == 1, (
        f"{shell}: PATH must be byte-identical across five prompts; distinct values seen:\n"
        + "\n".join(sorted(set(values)))
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_evaluating_one_snippet_twice_leaves_path_byte_identical(shell: str, arena: Arena) -> None:
    """S-039 (double-eval half) — the emitted stream itself is idempotent."""
    shell_abs = _require(shell)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    emitted = matrix.reconcile(arena.ocx, shell, project, arena.env(shell_abs))
    assert emitted.returncode == 0, f"{shell}: --reconcile must exit 0; stderr:\n{emitted.stderr}"
    assert emitted.stdout.strip(), f"{shell}: the fixture must emit a stream, or the double-eval proves nothing"

    body = "\n".join([matrix.probe(shell, "once", "PATH"), matrix.probe(shell, "once.list", "CFLAGS")])
    first = matrix.eval_snippet(
        shell, shell_abs, emitted.stdout, body, cwd=project, env=arena.env(shell_abs), script_dir=arena.scripts, name="once"
    )
    twice_body = "\n".join(
        [matrix.probe(shell, "twice", "PATH"), matrix.probe(shell, "twice.list", "CFLAGS")]
    )
    doubled = matrix.eval_snippet(
        shell,
        shell_abs,
        emitted.stdout + "\n" + emitted.stdout,
        twice_body,
        cwd=project,
        env=arena.env(shell_abs),
        script_dir=arena.scripts,
        name="twice",
    )
    assert first.returncode == 0 and doubled.returncode == 0, (
        f"{shell}: both evals must exit 0\nfirst:\n{first.stderr}\ndoubled:\n{doubled.stderr}"
    )
    assert _read(first, "once") == _read(doubled, "twice"), (
        f"{shell}: evaluating the snippet twice must leave PATH byte-identical"
    )
    assert _read(first, "once.list") == _read(doubled, "twice.list"), (
        f"{shell}: a list contribution must not be appended twice (append_unique)"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_constant_the_user_set_by_hand_is_restored_on_scope_exit(shell: str, arena: Arena) -> None:
    """S-002 / S-031 / C-015 — the prior is restored, never deleted, on leave."""
    project = _locked_project(arena, "alpha", 'JAVA_HOME = "/project/jdk"\n')
    outside = arena.projects / "outside"
    outside.mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.set_var(shell, "JAVA_HOME", "/my/jdk"),
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "inside", "JAVA_HOME"),
            matrix.cd_to(shell, outside),
            matrix.prompt(shell),
            matrix.probe(shell, "outside", "JAVA_HOME"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "inside") == "/project/jdk", f"{shell}: the project's intent wins inside the project"
    assert _read(result, "outside") == "/my/jdk", (
        f"{shell}: leaving must RESTORE the captured prior, not unset a variable the user set by hand"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_constant_overridden_after_apply_is_left_alone_on_exit(shell: str, arena: Arena) -> None:
    """C-015 rule 2 — the `C == L.applied` guard: a hand override survives the leave."""
    project = _locked_project(arena, "alpha", 'JAVA_HOME = "/project/jdk"\n')
    outside = arena.projects / "outside"
    outside.mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            # The user overrides AFTER ocx applied: now C != L.applied.
            matrix.set_var(shell, "JAVA_HOME", "/typed/by/hand"),
            matrix.cd_to(shell, outside),
            matrix.prompt(shell),
            matrix.probe(shell, "outside", "JAVA_HOME"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "outside") == "/typed/by/hand", (
        f"{shell}: a value ocx did not put there must be left alone on scope exit (C == L.applied guard)"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_prior_is_recaptured_when_the_projects_intent_changes(shell: str, arena: Arena) -> None:
    """S-031 (b)+(c) / C-018 — prior re-capture, so the leave restores the hand value."""
    project = _locked_project(arena, "alpha", 'JAVA_HOME = "/project/jdk"\n')
    outside = arena.projects / "outside"
    outside.mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.set_var(shell, "JAVA_HOME", "/my/jdk"),
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            _write_file_fragment(shell, project / "ocx.toml", '[env]\nJAVA_HOME = "/project/jdk2"\n'),
            matrix.prompt(shell),
            matrix.probe(shell, "inside", "JAVA_HOME"),
            matrix.cd_to(shell, outside),
            matrix.prompt(shell),
            matrix.probe(shell, "outside", "JAVA_HOME"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "inside") == "/project/jdk2", "the project's new intent must win inside the project"
    assert _read(result, "outside") == "/my/jdk", (
        f"{shell}: without prior re-capture the leave would delete a variable the user set by hand"
    )


# ---------------------------------------------------------------------------
# Tier 2 — separators, hostile values, foreign PATH state
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_space_separated_list_applies_and_reverts_around_a_foreign_value(shell: str, arena: Arena) -> None:
    """S-034 / C-014 — `CFLAGS` with `separator = " "` reverts by flank-delimited removal.

    A `Some(" ")` arm that removes nothing, or one that splits on the platform
    separator, passes every other row here and fails this one: the pre-apply
    value must come back byte-identical with the foreign flags preserved.
    """
    project = _locked_project(arena, "alpha", 'CFLAGS = { type = "list", separator = " ", value = "-DPROJECT_A" }\n')
    outside = arena.projects / "outside"
    outside.mkdir()
    foreign = "-O2 -Wall"

    result = _session(
        shell,
        arena,
        [
            matrix.set_var(shell, "CFLAGS", foreign),
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "inside", "CFLAGS"),
            matrix.cd_to(shell, outside),
            matrix.prompt(shell),
            matrix.probe(shell, "outside", "CFLAGS"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    inside = _read(result, "inside")
    assert "-DPROJECT_A" in inside.split(" "), f"{shell}: the contribution must be appended; got {inside!r}"
    assert "-O2" in inside and "-Wall" in inside, f"{shell}: foreign flags must survive the apply; got {inside!r}"
    assert _read(result, "outside") == foreign, (
        f"{shell}: the revert must restore the pre-apply value byte-identically with a ' ' separator; "
        f"got {_read(result, 'outside')!r}, expected {foreign!r}"
    )


@pytest.mark.parametrize("shell", matrix.ALL_SHELLS)
def test_a_hostile_path_element_is_escaped_not_executed(shell: str, arena: Arena) -> None:
    """S-026 (tier 1) — assert on the EMITTED string; a wrong escaper is a silent wrong value.

    `escape_value` is the double-quoted-context escaper and leaves `'` untouched,
    so an arm routed through it would execute `id` at every prompt. The emitted
    stream must never contain the raw injection sequence outside a safely quoted
    context, and evaluating it must produce the element verbatim.
    """
    project = _locked_project(arena, "alpha", f'PATH = {{ type = "path", value = "{_HOSTILE_SEGMENT}" }}\n')
    emitted = matrix.reconcile(arena.ocx, shell, project, arena.env())
    assert emitted.returncode == 0, f"{shell}: --reconcile must exit 0; stderr:\n{emitted.stderr}"
    assert emitted.stdout.strip(), f"{shell}: the fixture must emit a stream, or this check is vacuous"
    _assert_quote_context_holds(shell, emitted.stdout)


# The arms whose value escaper targets a DOUBLE-quoted context (`escape_value`,
# fish + nushell): there a `\'` needs no escaping at all, so the raw element is
# expected to appear contiguously. Every other arm quotes with `\'`, so a correct
# escaper necessarily breaks the raw sequence up.
_DOUBLE_QUOTED_ARMS = frozenset({"fish", "nushell"})


def _assert_quote_context_holds(shell: str, stream: str) -> None:
    """S-026 tier 1 — the arm's own escaper, asserted on the emitted string.

    Factored out so both colours are demonstrable on inputs this file controls
    (see ``test_the_quote_context_detector_reds_on_the_wrong_escaper``). Routing
    a single-quoted arm through ``escape_value`` leaves the raw `\'`-injection
    contiguous, which is exactly what makes it execute `id` at every prompt.
    """
    contiguous = _HOSTILE_SEGMENT in stream
    if shell in _DOUBLE_QUOTED_ARMS:
        assert contiguous, (
            f"{shell}: this arm escapes for a DOUBLE-quoted context, where a single quote is literal — "
            f"a broken-up value means the wrong escaper ran:\n{stream}"
        )
        return
    assert not contiguous, (
        f"{shell}: the emitted stream carries the raw quote-break {_HOSTILE_SEGMENT!r} — this arm "
        f"would close its quote and execute `id` at every prompt:\n{stream}"
    )


def test_the_quote_context_detector_reds_on_the_wrong_escaper(arena: Arena) -> None:
    """Both colours of the S-026 emitted-string detector, on synthetic streams."""
    correct_posix = "__ocx_p='/tmp/a'\\''\\'';id;'\\''\\''b'"
    wrong_posix = f"__ocx_p='{_HOSTILE_SEGMENT}'"
    _assert_quote_context_holds("bash", correct_posix)
    with pytest.raises(AssertionError, match="raw quote-break"):
        _assert_quote_context_holds("bash", wrong_posix)

    correct_fish = f'set -gx PATH "{_HOSTILE_SEGMENT}"'
    wrong_fish = "set -gx PATH '/tmp/a'\\''\\'';id;'\\''\\''b'"
    _assert_quote_context_holds("fish", correct_fish)
    with pytest.raises(AssertionError, match="wrong escaper"):
        _assert_quote_context_holds("fish", wrong_fish)


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_hostile_path_element_round_trips_through_a_real_shell(shell: str, arena: Arena) -> None:
    """S-026 (tier 2) — the value the shell ends up with is the value declared, byte for byte."""
    project = _locked_project(arena, "alpha", f'PATH = {{ type = "path", value = "{_HOSTILE_SEGMENT}" }}\n')

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "path", "PATH"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    segments = matrix.path_segments(_read(result, "path"))
    assert segments[0] == _HOSTILE_SEGMENT, (
        f"{shell}: the hostile element must arrive verbatim; got {segments[0]!r}"
    )
    assert "uid=" not in result.stdout and "uid=" not in result.stderr, (
        f"{shell}: `id` ran — the injection succeeded:\n{result.stdout}\n{result.stderr}"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_constant_with_every_hostile_character_round_trips(shell: str, arena: Arena) -> None:
    """S-026 / C-009 — the ledger holds RAW text, so a value survives one round trip unchanged."""
    toml_value = _HOSTILE_CONSTANT.replace("\\", "\\\\").replace('"', '\\"')
    project = _locked_project(arena, "alpha", f'WP14_HOSTILE = "{toml_value}"\n')

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "first", "WP14_HOSTILE"),
            matrix.prompt(shell),
            matrix.probe(shell, "second", "WP14_HOSTILE"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "first") == _HOSTILE_CONSTANT, (
        f"{shell}: got {_read(result, 'first')!r}, expected {_HOSTILE_CONSTANT!r}"
    )
    assert _read(result, "second") == _HOSTILE_CONSTANT, (
        f"{shell}: a second prompt must not double-escape a value carried through the ledger"
    )


@pytest.mark.parametrize("shell", _PROJECT_SCOPE_SHELLS)
def test_a_foreign_never_tracked_ocx_bin_dir_on_path_is_left_alone(shell: str, arena: Arena) -> None:
    """A hand-written profile line, or a second install, must survive activation untouched.

    The shipped `_clean_env` deliberately excludes this state, so it needs its
    own variant: the reconciler only ever retires what its own ledger recorded.
    """
    shell_abs = _require(shell)
    foreign = arena.projects / "foreign-ocx" / "bin"
    foreign.mkdir(parents=True)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    env = arena.env(shell_abs)
    env["PATH"] = os.pathsep.join([str(foreign), env["PATH"]])

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "inside", "PATH"),
            matrix.cd_to(shell, arena.projects),
            matrix.prompt(shell),
            matrix.probe(shell, "outside", "PATH"),
        ],
        env=env,
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert str(foreign) in matrix.path_segments(_read(result, "inside")), (
        f"{shell}: a foreign ocx bin dir must survive an apply"
    )
    assert str(foreign) in matrix.path_segments(_read(result, "outside")), (
        f"{shell}: a foreign ocx bin dir must survive a revert — the reconciler retires only what it recorded"
    )


# ---------------------------------------------------------------------------
# Tier 2 — the nushell arm
# ---------------------------------------------------------------------------


def test_the_nushell_arm_applies_the_global_scope_from_the_emitted_snippet(arena: Arena) -> None:
    """S-040 — nushell has no string `eval`, so the non-JSON `--reconcile --shell=nushell`
    stream goes through a file; the global toolchain still lands.

    This is the evaluable stream for a caller that holds no applier; the shipped
    shim applies the JSON plan instead, which the project-scope rows drive.
    """
    shell_abs = _require("nushell")
    global_toml = arena.ocx_home / "ocx.toml"
    global_toml.write_text('[env]\nWP14_GLOBAL = "from-global"\n', encoding="utf-8")
    locked = subprocess.run(
        [str(arena.ocx), "--offline", "--global", "lock"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
        cwd=str(arena.projects),
    )
    assert locked.returncode == 0, f"global lock must succeed; stderr:\n{locked.stderr}"

    emitted = matrix.reconcile(arena.ocx, "nushell", arena.projects, arena.env(shell_abs))
    assert emitted.returncode == 0, f"--reconcile must exit 0 for nushell; stderr:\n{emitted.stderr}"
    assert emitted.stdout.strip(), "the nushell arm must emit a stream, or this proves nothing"

    result = matrix.eval_snippet(
        "nushell",
        shell_abs,
        emitted.stdout,
        matrix.probe("nushell", "global", "WP14_GLOBAL"),
        cwd=arena.projects,
        env=arena.env(shell_abs),
        script_dir=arena.scripts,
        name="nu_global",
    )
    assert result.returncode == 0, f"nushell must evaluate the emitted stream\nstderr:\n{result.stderr}"
    assert _read(result, "global") == "from-global", (
        "the global scope must apply on the nushell arm through its file-sourced stream"
    )


def test_the_nushell_first_prompt_marker_reaches_no_child_and_skips_no_later_prompt(arena: Arena) -> None:
    """The first hook run does nothing; after it a child sees no marker and a later `cd` still applies,
    across a re-source too.
    """
    shell_abs = _require("nushell")
    _self_setup(arena, "nu")
    project = _locked_project(arena, "marker", 'WPN_MARKER = "on"\n')
    source = f"source {matrix.quote('nushell', str(arena.ocx_home / 'env.nu'))}"
    child = "print ('@@child@@' + (^sh -c 'echo ${__ocx_first_prompt-none}' | str trim))"

    output = matrix.pty_session(
        [shell_abs, "--no-config-file", "--execute", source],
        [
            child,
            source,
            child.replace("child", "resourced"),
            f"cd {matrix.quote('nushell', str(project))}",
            matrix.probe("nushell", "var", "WPN_MARKER"),
        ],
        cwd=arena.projects,
        env=arena.env(shell_abs, TERM="dumb"),
        controlling_tty=True,
    )

    found = matrix.probes(output)
    assert (found.get("child"), found.get("resourced")) == ("none", "none"), output
    assert found.get("var") == "on", f"the prompt after the `cd` must reconcile:\n{output}"


def test_the_shipped_env_nu_registers_a_reconcile_call(arena: Arena) -> None:
    """C-048 / S-040 — the nushell hook must invoke the reconciler, like every other arm."""
    _self_setup(arena, "nu")
    env_nu = arena.ocx_home / "env.nu"
    assert env_nu.is_file(), f"self setup must write {env_nu}"
    body = env_nu.read_text(encoding="utf-8")
    assert "reconcile" in body, f"{env_nu} never names the reconciler — nushell's hook cannot apply a project scope"
    assert "pre_prompt" in body, f"{env_nu} registers no per-prompt hook, so a project scope applies once at startup"
    assert "--shell-pid $nu.pid" in body, f"{env_nu} must hand the binary its own pid to claim a session token"


# ---------------------------------------------------------------------------
# Tier 2 — inheritance and containment
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("shell", ("bash", "zsh", "fish", "pwsh"))
def test_a_subshell_rewrites_the_carrier_in_its_own_environment_only(shell: str, arena: Arena) -> None:
    """S-023 — the subshell inherits the carrier atomically and cannot corrupt the parent's."""
    alpha = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (alpha / "binA").mkdir()
    bravo = _locked_project(arena, "bravo", _ENV_BLOCK_B)
    (bravo / "binB").mkdir()
    shell_abs = _require(shell)

    child = arena.scripts / f"child{matrix.ARMS[shell].extension}"
    child.write_text(
        "\n".join(
            [
                matrix.header(shell, arena.ocx),
                matrix.probe(shell, "child.inherited", "WP14_CONST"),
                matrix.cd_to(shell, bravo),
                matrix.prompt(shell),
                matrix.probe(shell, "child.after", "WP14_CONST"),
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    spawn = _run_child_fragment(shell, shell, shell_abs, child)

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, alpha),
            matrix.prompt(shell),
            spawn,
            matrix.probe(shell, "parent.after", "WP14_CONST"),
            matrix.probe(shell, "parent.path", "PATH"),
        ],
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "child.inherited") == "alpha", (
        f"{shell}: the subshell must inherit the parent's applied environment"
    )
    assert _read(result, "child.after") == "bravo", f"{shell}: the subshell must be able to switch projects"
    assert _read(result, "parent.after") == "alpha", (
        f"{shell}: the subshell's carrier rewrite must not reach the parent"
    )
    assert str(alpha / "binA") in matrix.path_segments(_read(result, "parent.path"))
    assert str(bravo / "binB") not in matrix.path_segments(_read(result, "parent.path")), (
        f"{shell}: the subshell's apply must be contained"
    )


def _run_child_fragment(parent: str, child: str, child_abs: str, script: Path) -> str:
    """Spawn ``child`` running ``script``, written in ``parent``'s own syntax.

    The two shells are different languages: the invocation has to be quoted for
    the shell that reads the line, and carry the flags the shell being launched
    understands.
    """
    words = [child_abs, *matrix.ARMS[child].flags, str(script)]
    literals = " ".join(matrix.quote(parent, word) for word in words)
    if parent == "pwsh":
        return f"& {literals}"
    if parent == "elvish":
        head = matrix.quote(parent, words[0])
        tail = " ".join(matrix.quote(parent, word) for word in words[1:])
        return f"(external {head}) {tail}"
    return literals


@pytest.mark.parametrize(
    ("parent", "child"),
    [("zsh", "bash"), ("bash", "fish"), ("bash", "pwsh"), ("zsh", "pwsh")],
)
def test_a_ledger_written_by_one_shell_is_read_by_another(parent: str, child: str, arena: Arena) -> None:
    """S-024 / C-009 — Invariant L-2 end to end: the child re-escapes from raw values.

    A pre-escaped value leaking into the ledger would be double-escaped by the
    inheriting shell and correctly escaped by none — silent and per-value. The
    hostile constant is the fixture that makes that visible.
    """
    parent_abs = _require(parent)
    child_abs = _require(child)
    toml_value = _HOSTILE_CONSTANT.replace("\\", "\\\\").replace('"', '\\"')
    project = _locked_project(arena, "alpha", f'WP14_HOSTILE = "{toml_value}"\nWP14_CONST = "alpha"\n')

    child_script = arena.scripts / f"cross_child{matrix.ARMS[child].extension}"
    child_script.write_text(
        "\n".join(
            [
                matrix.header(child, arena.ocx),
                matrix.probe(child, "child.inherited", "WP14_HOSTILE"),
                matrix.prompt(child),
                matrix.probe(child, "child.reapplied", "WP14_HOSTILE"),
                matrix.probe(child, "child.const", "WP14_CONST"),
            ]
        )
        + "\n",
        encoding="utf-8",
    )

    result = _session(
        parent,
        arena,
        [
            matrix.cd_to(parent, project),
            matrix.prompt(parent),
            _run_child_fragment(parent, child, child_abs, child_script),
        ],
        name=f"cross_{parent}_{child}",
        env=matrix.clean_env(arena.home, parent_abs, ocx_home=arena.ocx_home)
        | {"PATH": os.pathsep.join([str(Path(child_abs).parent), matrix.BASE_PATH, str(Path(parent_abs).parent)])},
    )
    assert result.returncode == 0, (
        f"{parent} -> {child}: the session must exit 0\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    assert _read(result, "child.inherited") == _HOSTILE_CONSTANT, (
        f"{parent} -> {child}: the applied value must cross the process boundary verbatim"
    )
    assert _read(result, "child.reapplied") == _HOSTILE_CONSTANT, (
        f"{parent} -> {child}: the child must re-escape from the ledger's RAW value, not re-escape shell text"
    )
    assert _read(result, "child.const") == "alpha"


# ---------------------------------------------------------------------------
# Tier 2 — carrier degradation and repair
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("label", "carrier"),
    [
        ("no-separator", "1"),
        ("empty-payload", "1."),
        ("no-tag", ".abc"),
        ("garbage-payload", "1.not-base64url-@@@"),
        ("unknown-tag", "x.abc"),
        ("future-tag", "3.eyJ2IjoxfQ"),
        ("current-tag-not-zlib", "2.eyJ2IjoxfQ"),
    ],
)
def test_an_unreadable_carrier_stands_the_hook_down_and_never_breaks_the_prompt(
    label: str, carrier: str, arena: Arena
) -> None:
    """S-028 / C-024 — every unreadable envelope: exit 0, one notice, nothing applied, nothing written over it."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    result = matrix.reconcile(arena.ocx, "bash", project, arena.env(), carrier=carrier)
    assert result.returncode == 0, (
        f"{label}: the hook path exits 0 in every state (C-051); got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "stopped updating this shell" in result.stdout, (
        f"{label}: an unreadable state must stand the hook down with one notice:\n{result.stdout}"
    )
    assert f"export {matrix.CARRIER}=" not in result.stdout, (
        f"{label}: an unreadable state is never written over (`unset {matrix.CARRIER}` is the shell's way out):\n{result.stdout}"
    )
    assert "WP14_CONST" not in result.stdout and str(project / "binA") not in result.stdout, (
        f"{label}: a stood-down hook applies nothing:\n{result.stdout}"
    )
    assert "panicked" not in result.stderr, f"{label}: the reconciler must never panic\n{result.stderr}"


def test_a_truncated_but_well_formed_carrier_stands_the_hook_down(arena: Arena) -> None:
    """S-028 — truncation of a genuinely valid payload, not a hand-typed string."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    first = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    match = re.search(rf"export {matrix.CARRIER}='([^']+)'", first.stdout)
    assert match, f"the fixture must emit a carrier to truncate:\n{first.stdout}"
    valid = match.group(1)
    truncated = valid[: len(valid) // 2]
    assert truncated != valid and len(truncated) > 2, "the truncation must actually remove bytes"

    result = matrix.reconcile(arena.ocx, "bash", project, arena.env(), carrier=truncated)
    assert result.returncode == 0, f"a truncated carrier must not break the prompt; stderr:\n{result.stderr}"
    assert "stopped updating this shell" in result.stdout, f"the hook must stand down:\n{result.stdout}"
    assert f"export {matrix.CARRIER}=" not in result.stdout, "an unreadable state is never written over"
    state = matrix.shell_state(arena.ocx, project, arena.env() | {matrix.CARRIER: truncated})
    assert state["carrier_present"] is True
    assert state["env_state"]["status"] == "unreadable", f"the report must call the value unreadable: {state['env_state']}"
    assert state["inert_reason"] == {"type": "state_unreadable", "first_prompt": False}, (
        "a corrupt carrier and an absent one are DIFFERENT reasons (C-006); got "
        f"{state['inert_reason']}"
    )


@pytest.mark.parametrize("shell", ("bash", "zsh", "fish", "pwsh"))
def test_unsetting_the_carrier_starts_over_and_leaves_what_was_applied_in_place(shell: str, arena: Arena) -> None:
    """S-021 / C-024 / C-027 — the start-over gesture, inside the project where S-021 places it.

    With the state gone, `D` is rebuilt from truth and applied afresh. Nothing records what the
    gone state had applied, and an intact absent state is not a lost one, so no owned-prefix repair
    runs (it is limited to a state that dropped every applied record): the old segment and the
    constant **stay**, exactly as the stand-down notice promises ("values already applied stay").
    A segment outside the owned prefix is left alone as well.
    """
    owned_old = arena.ocx_home / "packages" / "old" / "bin"
    owned_new = arena.ocx_home / "packages" / "new" / "bin"
    owned_old.mkdir(parents=True)
    owned_new.mkdir(parents=True)
    foreign = arena.projects / "foreign" / "bin"
    foreign.mkdir(parents=True)
    project = _locked_project(
        arena,
        "alpha",
        f'WP14_CONST = "alpha"\nPATH = {{ type = "path", value = "{owned_old}" }}\n',
    )
    shell_abs = _require(shell)
    env = arena.env(shell_abs)
    env["PATH"] = os.pathsep.join([str(foreign), env["PATH"]])

    result = _session(
        shell,
        arena,
        [
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "applied.path", "PATH"),
            matrix.unset_var(shell, matrix.CARRIER),
            matrix.probe(shell, "unset", matrix.CARRIER),
            _write_file_fragment(
                shell,
                project / "ocx.toml",
                f'[env]\nWP14_CONST = "alpha"\nPATH = {{ type = "path", value = "{owned_new}" }}\n',
            ),
            matrix.prompt(shell),
            matrix.probe(shell, "after.path", "PATH"),
            matrix.probe(shell, "after.const", "WP14_CONST"),
            matrix.probe(shell, "after.carrier", matrix.CARRIER),
        ],
        env=env,
    )
    assert result.returncode == 0, f"{shell}: the session must exit 0\nstderr:\n{result.stderr}"
    assert str(owned_old) in matrix.path_segments(_read(result, "applied.path")), (
        "the owned element must be applied first, or the repair proves nothing"
    )
    assert _read(result, "unset") == matrix.ABSENT, "the gesture must actually unset the carrier"
    after = matrix.path_segments(_read(result, "after.path"))
    assert after.count(str(owned_old)) == 1, (
        f"{shell}: nothing names the segment the gone state applied, so it stays — once, not duplicated; PATH was {after}"
    )
    assert str(owned_new) in after, f"{shell}: the newly declared segment must be applied; PATH was {after}"
    assert str(foreign) in after, (
        f"{shell}: a foreign segment must be left alone"
    )
    assert _read(result, "after.const") == "alpha", (
        f"{shell}: a constant must be LEFT IN PLACE after starting over — priors are gone, so it is never guess-unset"
    )
    assert _read(result, "after.carrier").startswith(f"{matrix.CARRIER_MAJOR}."), (
        f"{shell}: the next prompt must rebuild a carrier"
    )


def test_shell_state_distinguishes_an_absent_carrier_from_a_corrupt_one(arena: Arena) -> None:
    """S-022 reason 6 / C-006 — `first_prompt` is the distinction, and it is observable."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)

    absent = matrix.shell_state(arena.ocx, project, arena.env())
    assert absent["carrier_present"] is False
    assert absent["inert_reason"] == {"type": "state_unreadable", "first_prompt": True}

    corrupt = matrix.shell_state(arena.ocx, project, arena.env() | {matrix.CARRIER: "1.@@@not-a-payload"})
    assert corrupt["carrier_present"] is True
    assert corrupt["inert_reason"] == {"type": "state_unreadable", "first_prompt": False}


def test_an_over_cap_state_still_carries_a_decodable_marker(arena: Arena) -> None:
    """S-027 / C-004 / A-01 — over cap drops the applied records whole and keeps the session's identity.

    Driven by a project whose `[env]` alone exceeds the carrier cap even compressed, so the
    ladder has to drop the applied records rather than omit the variable — omission would lose
    the fingerprint with it and every later prompt would recompose, re-overflow and re-report.
    """
    project = _locked_project(
        arena, "big", "".join(f'WP14_BIG_{index:02d} = "{matrix.incompressible_text(index, 900)}"\n' for index in range(24))
    )

    emitted = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    assert emitted.returncode == 0, f"an over-cap project must not break the prompt; stderr:\n{emitted.stderr}"
    match = re.search(rf"export {matrix.CARRIER}='([^']+)'", emitted.stdout)
    assert match, (
        "the carrier must still be SET, to a marker-only state — omitting it loses the fingerprint too:\n"
        f"{emitted.stdout}"
    )
    carrier = match.group(1)
    assert len(carrier) <= 8_169, f"the state must fit the cap; got {len(carrier)} bytes"
    decoded = matrix.decode_carrier(carrier)
    assert decoded["truncated"] == "all_applied_dropped", f"got {decoded['truncated']!r}"
    assert decoded["applied"] == [], "the applied records are dropped whole, never partially retained"
    assert decoded["session"]["fp"], "the state must retain the fingerprint"

    state = matrix.shell_state(arena.ocx, project, arena.env() | {matrix.CARRIER: carrier})
    assert state["env_state"]["status"] == "readable", f"a truncated state is still readable: {state['env_state']}"
    assert any(note["type"] == "env_state_truncated" for note in state["notes"]), (
        f"the truncation must be reported from the state itself, never inferred from an absent carrier: {state['notes']}"
    )


# ---------------------------------------------------------------------------
# Tier 2 — the probe guard
# ---------------------------------------------------------------------------


def test_a_binary_removed_mid_session_makes_the_hook_a_silent_no_op(arena: Arena) -> None:
    """S-029 — nothing on stdout, nothing on stderr, exit 0, and the prompt still renders."""
    shell_abs = _require("bash")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    copied = arena.scripts / "ocx-copy"
    shutil.copy2(arena.ocx, copied)
    copied.chmod(0o755)

    body = "\n".join(
        [
            f"__ocx_exe={matrix.quote('bash', str(copied))}",
            matrix.cd_to("bash", project),
            matrix.prompt("bash"),
            matrix.probe("bash", "applied", "WP14_CONST"),
            f"rm -f {matrix.quote('bash', str(copied))}",
            # The emitted hook body's own guard shape: no binary, no exec, no noise.
            'if [ -x "$__ocx_exe" ]; then ' + matrix.prompt("bash").replace("\n", " ") + "; fi",
            matrix.probe("bash", "after", "WP14_CONST"),
            "echo READY",
        ]
    )
    result = matrix.run_script(
        "bash", shell_abs, body, cwd=project, env=arena.env(shell_abs), script_dir=arena.scripts, name="probe_guard"
    )
    assert result.returncode == 0, f"a removed binary must not break the shell; stderr:\n{result.stderr}"
    assert _read(result, "applied") == "alpha"
    assert _read(result, "after") == "alpha", "the environment must be left exactly as it was"
    assert "READY" in result.stdout, "the prompt must keep rendering after the binary disappears"
    assert "No such file" not in result.stderr, f"the guard must be silent; stderr:\n{result.stderr}"


def test_a_binary_that_rejects_reconcile_emits_nothing_on_either_stream(arena: Arena) -> None:
    """S-030 — a rollback to a pre-hook ocx must be invisible, not one usage error per prompt.

    The stand-in is a script that behaves like a binary with no `--reconcile`
    flag: clap's unknown-argument error on stderr and exit 64. The emitted hook
    body discards that stderr and ignores the status, so the shell sees nothing.
    """
    shell_abs = _require("bash")
    old_ocx = arena.scripts / "old-ocx"
    old_ocx.write_text(
        "#!/bin/sh\n"
        "echo \"error: unexpected argument '--reconcile' found\" >&2\n"
        "exit 64\n",
        encoding="utf-8",
    )
    old_ocx.chmod(0o755)

    body = "\n".join(
        [
            f"__ocx_exe={matrix.quote('bash', str(old_ocx))}",
            # Exactly the shape the emitted body uses: stderr discarded, status ignored.
            'eval "$("$__ocx_exe" --offline self activate --reconcile --shell=bash 2>/dev/null || true)"',
            "echo READY",
        ]
    )
    result = matrix.run_script(
        "bash", shell_abs, body, cwd=arena.projects, env=arena.env(shell_abs), script_dir=arena.scripts, name="rollback"
    )
    assert result.returncode == 0, f"a rollback must not break the prompt; rc={result.returncode}"
    assert result.stdout.strip() == "READY", f"nothing may reach stdout:\n{result.stdout!r}"
    assert result.stderr.strip() == "", f"nothing may reach stderr:\n{result.stderr!r}"


# ---------------------------------------------------------------------------
# Tier 2 — `set -u` safety
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("shell", ("sh", "dash", "ash", "bash", "zsh"))
def test_the_first_prompt_is_safe_under_set_u(shell: str, arena: Arena) -> None:
    """S-025 / C-046 — every ledger read uses default expansion; the carrier is unset by construction."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    result = _session(
        shell,
        arena,
        [
            matrix.strict_mode(shell),
            matrix.probe(shell, "carrier", matrix.CARRIER),
            matrix.cd_to(shell, project),
            matrix.prompt(shell),
            matrix.probe(shell, "const", "WP14_CONST"),
            matrix.prompt(shell),
            matrix.probe(shell, "const2", "WP14_CONST"),
            "echo READY",
        ],
    )
    assert result.returncode == 0, (
        f"{shell}: `set -u` must not turn the first prompt into an unbound-variable error\n"
        f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    assert _read(result, "carrier") == matrix.ABSENT, "the carrier must be unset for this to be the first-prompt case"
    assert "unbound variable" not in result.stderr and "parameter not set" not in result.stderr, (
        f"{shell}: stderr carries an unbound-variable diagnostic:\n{result.stderr}"
    )
    assert _read(result, "const") == "alpha"
    assert "READY" in result.stdout


# ---------------------------------------------------------------------------
# Tier 2 — consent
# ---------------------------------------------------------------------------


def test_a_fresh_clone_is_inert(arena: Arena) -> None:
    """S-011 — a clone carrying ocx.toml + ocx.lock and no stamp changes nothing."""
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    clone = _clone_of(source, arena.projects / "clone")

    state = matrix.shell_state(arena.ocx, clone, arena.env())
    assert state["project_stamped"] is False, "the clone must carry no stamp, or the row proves nothing"
    assert state["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"a fresh clone must be inert; got {state['inert_reason']}"
    )

    emitted = _second_prompt(arena, clone, arena.env())
    assert emitted.returncode == 0
    assert "export WP14_CONST=" not in emitted.stdout, (
        f"an inert project must apply ZERO env change:\n{emitted.stdout}"
    )
    assert "is not activated" in emitted.stdout, (
        f"exactly one hint line must be emitted by the second prompt of a new shell:\n{emitted.stdout}"
    )
    assert not matrix.stamp_dir(arena.ocx_home, state["project_key"]).exists(), (
        "the activation path must never write a stamp (A-26/A-29)"
    )


def _consent(
    arena: Arena,
    verb: str,
    cwd: Path,
    *args: str,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run ``ocx shell allow`` / ``ocx shell revoke`` in ``cwd``."""
    return subprocess.run(
        [str(arena.ocx), "--offline", *args, "shell", verb],
        cwd=str(cwd),
        capture_output=True,
        check=False,
        text=True,
        env=arena.env() if env is None else env,
    )


def _all_stamps(arena: Arena) -> list[Path]:
    """Every consent stamp under this run's isolated ``$OCX_HOME``."""
    return sorted((arena.ocx_home / "state" / "projects").glob("*/consent.json"))


def test_shell_allow_ignores_the_no_consent_env_var(arena: Arena) -> None:
    """``OCX_NO_CONSENT=1 ocx shell allow`` stamps anyway (ocx-sh/ocx#400).

    The one invariant here whose regression is a silent security *downgrade* in
    reverse: every other writer routes through
    ``project_context::record_activation_consent_over``, where the variable is
    read, and ``shell allow`` deliberately does not — it calls
    ``project::consent::record`` directly, because it **is** the explicit human
    gesture the variable exists to tell machine invocation apart from. Move the
    gate down into ``record`` and an exported variable silently disables the
    command a user reaches for to undo exactly that state.

    The ``ocx lock`` arm is a negative control on the same arena and the same
    env dict: without it, a run where ``OCX_NO_CONSENT`` never reached the
    binary at all would pass this test.
    """
    env = arena.env(OCX_NO_CONSENT="1")

    project = arena.projects / "suppressed"
    matrix.write_project(project, _ENV_BLOCK_A)
    locked = matrix.run_lock(arena.ocx, project, env)
    assert locked.returncode == 0, f"ocx lock must succeed for the fixture; stderr:\n{locked.stderr}"
    assert _all_stamps(arena) == [], (
        "negative control: OCX_NO_CONSENT must suppress `ocx lock`'s stamp, or the "
        "arm below proves nothing about `ocx shell allow` ignoring it"
    )

    allowed = _consent(arena, "allow", project, env=env)
    assert allowed.returncode == 0, f"`ocx shell allow` must succeed:\n{allowed.stderr}"

    key = matrix.project_key(arena.ocx, project, env)
    assert _all_stamps(arena) == [matrix.stamp_dir(arena.ocx_home, key) / "consent.json"], (
        "`ocx shell allow` must write exactly one stamp, for this project, even "
        f"under OCX_NO_CONSENT=1; got {_all_stamps(arena)}"
    )


def test_shell_allow_only_claims_this_shell_for_this_shells_project(arena: Arena) -> None:
    """The success line's promise is scoped to the project this shell resolves.

    A consent stamp reaches a running shell because the stamp is a member of
    *that* shell's watch set, which holds the project its own prompt walk
    resolved. Consent to any other project — an explicit ``PATH``, a
    ``--project`` selector — moves nothing this shell watches, so promising
    "the next prompt in this shell" would be false.

    Three runs, so neither half can pass vacuously: the walk-from-cwd case must
    say "in this shell", and both redirected cases must not.
    """
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    outside = arena.projects / "elsewhere"
    outside.mkdir()

    def allow(cwd: Path, *args: str) -> str:
        result = subprocess.run(
            [str(arena.ocx), "--offline", *args],
            cwd=str(cwd),
            capture_output=True,
            check=False,
            text=True,
            env=arena.env(),
        )
        assert result.returncode == 0, f"`ocx {' '.join(args)}` must succeed:\n{result.stderr}"
        # Status lines go to stderr; stdout stays the data channel.
        return result.stderr

    own = allow(project, "shell", "allow")
    assert "active at the next prompt in this shell" in own, (
        f"consenting to the project the cwd resolves reaches this shell's next prompt; got {own!r}"
    )

    by_path = allow(outside, "shell", "allow", str(project))
    assert "in this shell" not in by_path, (
        f"an explicit PATH consents to a project this shell does not watch; got {by_path!r}"
    )
    assert "active at the next prompt there" in by_path, (
        f"the line must still say when the grant takes effect; got {by_path!r}"
    )

    by_selector = allow(outside, "--project", str(project / "ocx.toml"), "shell", "allow")
    assert "in this shell" not in by_selector, (
        f"`--project` redirects the resolution just as a PATH does; got {by_selector!r}"
    )


def test_shell_allow_consents_a_clone_and_revoke_takes_it_back(arena: Arena) -> None:
    """Finding 9(b) — the consent gesture, and its undo, as a round trip.

    Every assertion is paired with its opposite state on the same clone, so no
    half of it can pass for a command that does nothing: inert before allow,
    active after; stamped after allow, unstamped after revoke; and the env the
    project declares actually reaches the emitted stream only in the middle.

    Red state: delete the ``consent::record`` call in ``shell_allow.rs`` and the
    post-allow half fails; delete the ``remove_file`` in ``consent::revoke`` and
    the post-revoke half fails.
    """
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    clone = _clone_of(source, arena.projects / "clone")
    (clone / "binA").mkdir(exist_ok=True)

    before = matrix.shell_state(arena.ocx, clone, arena.env())
    key = before["project_key"]
    assert before["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"the clone must start inert, or the grant below proves nothing; got {before['inert_reason']}"
    )
    assert before.get("grant") is None, "an inert project names no granting clause"

    allowed = _consent(arena, "allow", clone)
    assert allowed.returncode == 0, f"`ocx shell allow` must succeed:\n{allowed.stderr}"
    assert (matrix.stamp_dir(arena.ocx_home, key) / "consent.json").is_file(), (
        "`ocx shell allow` must write the stamp the mutating commands write"
    )

    # Outside a live shell there is no carrier, so the reason ladder still has
    # `state_unreadable` to report — what must be gone is the *consent*
    # refusal, and the grant is what says so.
    after = matrix.shell_state(arena.ocx, clone, arena.env())
    assert after["inert_reason"]["type"] == "state_unreadable", (
        f"consent must no longer be the refusal; got {after['inert_reason']}"
    )
    assert after["project_stamped"] is True, "the stamp must be readable back through the predicate"
    assert after["grant"] == "stamp", f"the report must name the clause that granted; got {after['grant']}"
    assert after["stamp_written_at"], "a stamp grant must carry the instant the stamp records"
    emitted = matrix.reconcile(arena.ocx, "bash", clone, arena.env())
    assert "export WP14_CONST='alpha'" in emitted.stdout, (
        f"consent granted here must actually apply the project's env:\n{emitted.stdout}"
    )

    revoked = _consent(arena, "revoke", clone)
    assert revoked.returncode == 0, f"`ocx shell revoke` must succeed:\n{revoked.stderr}"
    assert not (matrix.stamp_dir(arena.ocx_home, key) / "consent.json").exists(), (
        "revoking must remove the stamp, not merely report that it did"
    )
    back = matrix.shell_state(arena.ocx, clone, arena.env())
    assert back["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"a revoke is effective at the very next prompt; got {back['inert_reason']}"
    )
    assert back.get("grant") is None

    # Idempotent: revoking what is already gone is the state the caller asked
    # for, not a failure (owner rule: no block on a common benign state).
    again = _consent(arena, "revoke", clone)
    assert again.returncode == 0, f"a second revoke must be exit 0:\n{again.stderr}"
    assert "nothing to revoke" in (again.stderr + again.stdout).lower(), (
        f"the no-op must say so rather than pretending it removed something:\n{again.stderr}"
    )


def test_shell_allow_refuses_the_ocx_home(arena: Arena) -> None:
    """A-44 — the ocx home toolchain is always consented and never stamped.

    The guard lives in ``consent::record``; this is the CLI half of it, and the
    ordinary-project arm is what stops the test passing for a `shell allow`
    that refuses everything.
    """
    matrix.write_project(arena.ocx_home, 'WP14_GLOBAL = "home-tier"\n')

    refused = _consent(arena, "allow", arena.ocx_home, "--global")
    assert refused.returncode == 64, (
        f"stamping the ocx home is a usage error, not a silent success; "
        f"got {refused.returncode}\nstdout:\n{refused.stdout}\nstderr:\n{refused.stderr}"
    )
    # Since #485 the walk never adopts `$OCX_HOME/ocx.toml` as a project, so
    # `shell state` there carries no project key at all — and with no key
    # there is nothing a stamp could be filed under.
    home_key = matrix.shell_state(arena.ocx, arena.ocx_home, arena.env()).get("project_key")
    assert home_key is None, (
        f"A-44/#485: $OCX_HOME must not resolve to a project key; got {home_key!r}"
    )
    assert not (arena.ocx_home / "state" / "projects").exists() or not any(
        (arena.ocx_home / "state" / "projects").iterdir()
    ), "A-44: `state/projects/<key-for-$OCX_HOME>/` must never exist"

    # Discrimination: an ordinary project under the same home still consents.
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    ordinary = _consent(arena, "allow", source)
    assert ordinary.returncode == 0, f"the refusal must be scoped to the ocx home:\n{ordinary.stderr}"


def test_the_inert_hint_names_the_command_that_grants(arena: Arena) -> None:
    """Finding 9(b) — the hint must not dead-end at a read-only diagnostic.

    ``ocx shell state`` explains the refusal and can do nothing about it. The
    prompt's one line has to name the gesture as well, or a user who follows it
    learns why and still has nothing to type.

    Red state: drop ``ocx shell allow`` from the hint in ``activation.rs`` and
    the first assertion fails; the second holds the diagnostic in place so the
    fix cannot be "swap one for the other".
    """
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    clone = _clone_of(source, arena.projects / "clone")

    emitted = _second_prompt(arena, clone, arena.env())
    assert "is not activated" in emitted.stdout, f"the clone must be refused:\n{emitted.stdout}"
    assert "ocx shell allow" in emitted.stdout, (
        f"the hint must name the command that grants consent:\n{emitted.stdout}"
    )
    assert "ocx shell state" in emitted.stdout, (
        f"and must keep naming the command that explains the refusal:\n{emitted.stdout}"
    )


def test_the_global_toolchain_composes_regardless_of_project_consent(arena: Arena) -> None:
    """Owner decision — the ocx home toolchain is ALWAYS consented.

    ``$OCX_HOME/ocx.toml`` is the user's own file; it is controlled by the user
    by definition, so no consent clause gates it. ``compose`` resolves the global
    tier before consent is consulted, and every refusal arm returns that same
    outcome. This test is the durable form of "do not put a gate here": it goes
    red the moment the global scope is made conditional on a project verdict.
    """
    matrix.write_project(arena.ocx_home, 'WP14_GLOBAL = "home-tier"\n')
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    clone = _clone_of(source, arena.projects / "clone")

    # Arm 1 — the project-specific config (the clone's own ocx.toml + ocx.lock)
    # is present and refused. The global tier still applies.
    state = matrix.shell_state(arena.ocx, clone, arena.env())
    assert state["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"the clone must be inert, or neither arm proves anything; got {state['inert_reason']}"
    )
    inert = matrix.reconcile(arena.ocx, "bash", clone, arena.env())
    assert "export WP14_GLOBAL='home-tier'" in inert.stdout, (
        f"the global toolchain is always consented — an inert project must not suppress it:\n{inert.stdout}"
    )
    assert "export WP14_CONST=" not in inert.stdout, (
        f"the refused project scope must still apply nothing:\n{inert.stdout}"
    )

    # Arm 2 — an explicit `[shell.consent]` exists and grants a DIFFERENT
    # directory. A whitelist that names someone else is not a gate on the home
    # tier either.
    (arena.ocx_home / "config.toml").write_text(
        f'[shell.consent]\npaths = ["{source}"]\n', encoding="utf-8"
    )
    gated = matrix.reconcile(arena.ocx, "bash", clone, arena.env())
    assert "export WP14_GLOBAL='home-tier'" in gated.stdout, (
        f"a `[shell.consent]` table that grants another directory must not withdraw the home tier:\n{gated.stdout}"
    )
    assert "export WP14_CONST=" not in gated.stdout, (
        f"the grant names `source`, not `clone` — the clone's own scope stays withheld:\n{gated.stdout}"
    )


def test_a_project_with_no_lock_at_all_is_inert(arena: Arena) -> None:
    """S-011 vacuity edge / C-025 — an EMPTY source set never satisfies clause 2.

    The clone that carries `[env] PATH = { type = "path", value = "bin" }` and no
    lock is precisely the project this decision exists to stop.
    """
    project = arena.projects / "nolock"
    matrix.write_project(project, 'PATH = { type = "path", value = "bin" }\n')
    (project / "bin").mkdir()

    state = matrix.shell_state(arena.ocx, project, arena.env())
    assert state["inert_reason"] == {"type": "lock_unavailable"}
    emitted = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    assert str(project / "bin") not in emitted.stdout, (
        f"a lockless clone must not put its own bin dir PATH-front:\n{emitted.stdout}"
    )


def test_an_unreadable_lock_is_inert_exactly_like_an_absent_one(arena: Arena) -> None:
    """S-011 edge — absent, unreadable and unparseable share one outcome."""
    if os.geteuid() == 0:
        pytest.skip("running as root: chmod 000 does not make a file unreadable, so the cause cannot be observed")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    lock = project / "ocx.lock"
    lock.chmod(0o000)
    try:
        with pytest.raises(PermissionError):
            lock.read_text(encoding="utf-8")
        state = matrix.shell_state(arena.ocx, project, arena.env())
    finally:
        lock.chmod(0o644)
    assert state["inert_reason"] == {"type": "lock_unavailable"}


def test_an_unparseable_lock_is_inert_exactly_like_an_absent_one(arena: Arena) -> None:
    """S-011 edge — the third member of the one-outcome trio."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "ocx.lock").write_text("this is not TOML {[", encoding="utf-8")
    state = matrix.shell_state(arena.ocx, project, arena.env())
    assert state["inert_reason"] == {"type": "lock_unavailable"}


def test_a_paths_granted_project_activates_and_writes_no_stamp(arena: Arena) -> None:
    """S-012 / C-027 / A-26 — both arms: `Activate` AND `state/projects/<key>/` absent."""
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    clone = _clone_of(source, arena.projects / "granted")
    (clone / "binA").mkdir(exist_ok=True)

    key = matrix.shell_state(arena.ocx, clone, arena.env())["project_key"]
    assert not matrix.stamp_dir(arena.ocx_home, key).exists(), "the clone must start unstamped"

    granted = arena.env(OCX_CONSENT_PATHS=str(clone))
    state = matrix.shell_state(arena.ocx, clone, granted)
    assert state["inert_reason"]["type"] != "no_stamp_no_grant", (
        f"a paths grant must activate; got {state['inert_reason']}"
    )
    emitted = matrix.reconcile(arena.ocx, "bash", clone, granted)
    assert "export WP14_CONST='alpha'" in emitted.stdout, f"the grant must actually apply:\n{emitted.stdout}"
    assert not matrix.stamp_dir(arena.ocx_home, key).exists(), (
        "A-26: a grant writes NO stamp — `state/projects/<key>/` must stay absent before, during and after"
    )

    # Revoking is immediately effective precisely because no stamp was derived.
    revoked = matrix.shell_state(arena.ocx, clone, arena.env())
    assert revoked["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"revoking a paths grant must be effective at the very next prompt; got {revoked['inert_reason']}"
    )


def test_a_paths_grant_does_not_match_a_sibling_with_a_longer_name(arena: Arena) -> None:
    """S-043 — exact directory, no prefix, no glob: `/p` must not grant `/p-evil`."""
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    victim = _clone_of(source, arena.projects / "project")
    evil = _clone_of(source, arena.projects / "project-evil")

    granted = arena.env(OCX_CONSENT_PATHS=str(victim))
    assert matrix.shell_state(arena.ocx, victim, granted)["inert_reason"]["type"] != "no_stamp_no_grant"
    assert matrix.shell_state(arena.ocx, evil, granted)["inert_reason"]["type"] == "no_stamp_no_grant", (
        "a `paths` entry must not match a sibling whose name merely starts with it"
    )


def test_a_paths_subtree_grant_activates_the_named_directory_and_not_a_sibling(arena: Arena) -> None:
    """C-025 clause 3 / C-031 — the subtree form (``<dir>/*``) grants ``<dir>`` and
    every project beneath it, matched component-wise, never a sibling whose name
    merely starts with ``<dir>``'s own name.

    ``c031_the_env_channel_carries_a_subtree_entry_intact`` (``config/shell.rs``)
    proves the matcher and the env-channel split in isolation; this is the
    acceptance-level round trip neither unit test reaches — env-parse
    (``OCX_CONSENT_PATHS=<dir>/*``) through the real activation decision
    (``ocx shell state``) to the emitted environment (``--reconcile``).

    The grant below names ``project`` itself, never the two clones' shared
    parent: granting the parent would legitimately cover BOTH ``project`` and
    ``project-evil``, and the negative assertion — the whole point of this test
    — would then prove nothing.
    """
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    project = _clone_of(source, arena.projects / "project")
    (project / "binA").mkdir(exist_ok=True)
    evil = _clone_of(source, arena.projects / "project-evil")
    (evil / "binA").mkdir(exist_ok=True)

    granted = arena.env(OCX_CONSENT_PATHS=str(project / "*"))

    state = matrix.shell_state(arena.ocx, project, granted)
    assert state["inert_reason"]["type"] != "no_stamp_no_grant", (
        f"the subtree grant must cover the directory it names; got {state['inert_reason']}"
    )
    emitted = matrix.reconcile(arena.ocx, "bash", project, granted)
    assert "export WP14_CONST='alpha'" in emitted.stdout, (
        f"the grant must actually apply the project's env, not merely flip the state predicate:\n{emitted.stdout}"
    )

    evil_state = matrix.shell_state(arena.ocx, evil, granted)
    assert evil_state["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"a `<dir>/*` entry must not match a sibling whose name merely starts with `<dir>`'s name; "
        f"got {evil_state['inert_reason']}"
    )
    evil_emitted = matrix.reconcile(arena.ocx, "bash", evil, granted)
    assert "export WP14_CONST=" not in evil_emitted.stdout, (
        f"the sibling must apply nothing, not merely report itself inert:\n{evil_emitted.stdout}"
    )


def test_a_namespaces_grant_goes_inert_when_a_source_leaves_it(arena: Arena) -> None:
    """S-012 edge / C-025 clause 2 — the quantifier re-runs every prompt, with no stamp."""
    project = arena.projects / "ns"
    matrix.write_project(project, _ENV_BLOCK_A, tools_block='[tools]\nhello = "ghcr.io/acme/hello:1"\n')
    matrix.write_lock(project, matrix.lock_tool("hello", "ghcr.io/acme/hello"))

    granted = arena.env(OCX_CONSENT_NAMESPACES="ghcr.io/acme")
    inside = matrix.shell_state(arena.ocx, project, granted)
    assert inside["inert_reason"]["type"] != "no_stamp_no_grant", (
        f"the grant must cover the whole source set; got {inside['inert_reason']}"
    )
    key = inside["project_key"]
    assert not matrix.stamp_dir(arena.ocx_home, key).exists(), "a namespaces grant writes no stamp either"

    # A second source arrives that the grant does not cover.
    matrix.write_lock(
        project,
        matrix.lock_tool("hello", "ghcr.io/acme/hello") + "\n" + matrix.lock_tool("evil", "ghcr.io/evil/tool"),
    )
    after = matrix.shell_state(arena.ocx, project, granted)
    assert after["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"one source leaving the grant must make the project inert at the next prompt; got {after['inert_reason']}"
    )
    assert "ghcr.io/evil" in after["inert_reason"]["derived_sources"]


def test_a_same_cardinality_source_swap_re_prompts_a_stamped_project(arena: Arena) -> None:
    """S-013 — `ghcr.io/acme → ghcr.io/evil` is drift even though the set size is unchanged."""
    project = arena.projects / "stamped"
    matrix.write_project(project, _ENV_BLOCK_A, tools_block='[tools]\nhello = "ghcr.io/acme/hello:1"\n')
    matrix.write_lock(project, matrix.lock_tool("hello", "ghcr.io/acme/hello"))

    key = matrix.shell_state(arena.ocx, project, arena.env())["project_key"]
    stamp = matrix.stamp_dir(arena.ocx_home, key)
    stamp.mkdir(parents=True)
    (stamp / "consent.json").write_text(
        json.dumps(
            {
                "v": 1,
                "project_dir": str(project.resolve()),
                "sources": ["ghcr.io/acme"],
                "stamped_at": "2026-01-01T00:00:00Z",
            }
        ),
        encoding="utf-8",
    )
    before = matrix.shell_state(arena.ocx, project, arena.env())
    assert before["project_stamped"] is True, "the hand-written stamp must be accepted, or the drift row is vacuous"
    assert before["inert_reason"]["type"] != "source_set_drift"

    matrix.write_lock(project, matrix.lock_tool("hello", "ghcr.io/evil/tool"))
    after = matrix.shell_state(arena.ocx, project, arena.env())
    assert after["inert_reason"] == {"type": "source_set_drift", "new_sources": ["ghcr.io/evil"]}, (
        f"the reason must NAME the source that is new; got {after['inert_reason']}"
    )


def test_growth_inside_an_already_stamped_source_does_not_re_prompt(arena: Arena) -> None:
    """S-013 — ordinary growth INSIDE a stamped source is a subset, so it is not drift."""
    project = arena.projects / "grow"
    matrix.write_project(project, _ENV_BLOCK_A, tools_block='[tools]\nhello = "ghcr.io/acme/hello:1"\n')
    matrix.write_lock(project, matrix.lock_tool("hello", "ghcr.io/acme/hello"))

    key = matrix.shell_state(arena.ocx, project, arena.env())["project_key"]
    stamp = matrix.stamp_dir(arena.ocx_home, key)
    stamp.mkdir(parents=True)
    (stamp / "consent.json").write_text(
        json.dumps(
            {
                "v": 1,
                "project_dir": str(project.resolve()),
                "sources": ["ghcr.io/acme"],
                "stamped_at": "2026-01-01T00:00:00Z",
            }
        ),
        encoding="utf-8",
    )
    matrix.write_lock(
        project,
        matrix.lock_tool("hello", "ghcr.io/acme/hello") + "\n" + matrix.lock_tool("other", "ghcr.io/acme/other"),
    )
    state = matrix.shell_state(arena.ocx, project, arena.env())
    assert state["inert_reason"]["type"] != "source_set_drift", (
        f"a new repository inside a stamped source is a subset, not drift; got {state['inert_reason']}"
    )


def test_a_port_bearing_registry_is_a_distinct_consent_source(arena: Arena) -> None:
    """S-013 edge / C-026 — `localhost:5000` and `localhost` must never be the same source."""
    project = arena.projects / "ported"
    matrix.write_project(project, _ENV_BLOCK_A, tools_block='[tools]\nhello = "localhost:5000/acme/hello:1"\n')
    matrix.write_lock(project, matrix.lock_tool("hello", "localhost:5000/acme/hello"))

    derived = matrix.shell_state(arena.ocx, project, arena.env())["inert_reason"]["derived_sources"]
    assert derived == ["localhost:5000/acme"], f"the port must be preserved in the source; got {derived}"

    portless = matrix.shell_state(arena.ocx, project, arena.env(OCX_CONSENT_NAMESPACES="localhost/acme"))
    assert portless["inert_reason"]["type"] == "no_stamp_no_grant", (
        "a portless grant must not cover a ported registry"
    )
    ported = matrix.shell_state(arena.ocx, project, arena.env(OCX_CONSENT_NAMESPACES="localhost:5000/acme"))
    assert ported["inert_reason"]["type"] != "no_stamp_no_grant"


@pytest.mark.parametrize(
    "value",
    ["ghcr.io/acme/*,", "ghcr.io/acme,,other.io/team", ",", ""],
)
def test_empty_tokens_in_the_namespace_env_channel_grant_nothing(value: str, arena: Arena) -> None:
    """S-037 — an empty token must never become a pattern that matches an untrusted source.

    Asserted against `ghcr.io/evil/tool`, which no listed pattern covers. A parser
    that keeps empty tokens makes this source start matching — the named fault
    injection for this row.
    """
    project = arena.projects / "evil"
    matrix.write_project(project, _ENV_BLOCK_A, tools_block='[tools]\nevil = "ghcr.io/evil/tool:1"\n')
    matrix.write_lock(project, matrix.lock_tool("evil", "ghcr.io/evil/tool"))

    state = matrix.shell_state(arena.ocx, project, arena.env(OCX_CONSENT_NAMESPACES=value))
    assert state["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"OCX_CONSENT_NAMESPACES={value!r} must grant nothing to ghcr.io/evil; got {state['inert_reason']}"
    )
    tested = state["inert_reason"]["namespaces_tested"]
    assert "" not in tested, f"an empty token reached the pattern set: {tested}"
    assert all(pattern for pattern in tested), f"an empty pattern reached the matcher: {tested}"


def test_an_empty_token_in_the_path_env_channel_grants_nothing(arena: Arena) -> None:
    """S-037 (paths half) — an empty token must not become a PathBuf that matches any project."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    clone = _clone_of(project, arena.projects / "clone")

    state = matrix.shell_state(arena.ocx, clone, arena.env(OCX_CONSENT_PATHS=os.pathsep))
    assert state["inert_reason"]["type"] == "no_stamp_no_grant", (
        f"an OS-separator-only OCX_CONSENT_PATHS must grant nothing; got {state['inert_reason']}"
    )
    assert all(str(path) for path in state["inert_reason"]["paths_tested"]), (
        f"an empty path reached the comparison: {state['inert_reason']['paths_tested']}"
    )


def test_a_grant_arriving_mid_session_activates_at_the_next_prompt(arena: Arena) -> None:
    """S-011 edge / C-042 — the negative verdict is cached, and the cache is expirable."""
    shell_abs = _require("bash")
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (source / "binA").mkdir()
    clone = _clone_of(source, arena.projects / "clone")
    (clone / "binA").mkdir(exist_ok=True)

    result = _session(
        "bash",
        arena,
        [
            matrix.cd_to("bash", clone),
            matrix.prompt("bash"),
            matrix.probe("bash", "inert", "WP14_CONST"),
            matrix.set_var("bash", "OCX_CONSENT_PATHS", str(clone)),
            matrix.prompt("bash"),
            matrix.probe("bash", "granted", "WP14_CONST"),
        ],
        env=arena.env(shell_abs),
    )
    assert result.returncode == 0, f"the session must exit 0\nstderr:\n{result.stderr}"
    assert _read(result, "inert") == matrix.ABSENT, "the clone must start inert"
    assert _read(result, "granted") == "alpha", (
        "exporting OCX_CONSENT_PATHS must activate at the NEXT PROMPT, not at the next shell start — "
        "the raw values are folded into the fingerprint (C-019)"
    )


@pytest.mark.parametrize("command", (["env"], ["inspect"], ["shell", "state"], ["self", "activate", "--reconcile", "--shell=bash"]))
def test_a_read_only_command_never_writes_a_consent_stamp(command: list[str], arena: Arena) -> None:
    """A-29 / S-012 — the stamp-writer allowlist is closed, and these four are not on it."""
    source = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    clone = _clone_of(source, arena.projects / "clone")
    key = matrix.shell_state(arena.ocx, clone, arena.env())["project_key"]
    stamp = matrix.stamp_dir(arena.ocx_home, key)
    assert not stamp.exists(), "the clone must start unstamped"

    granted = arena.env(OCX_CONSENT_PATHS=str(clone))
    subprocess.run(
        [str(arena.ocx), "--offline", *command],
        cwd=str(clone),
        capture_output=True,
        check=False,
        text=True,
        env=granted,
    )
    assert not stamp.exists(), (
        f"`ocx {' '.join(command)}` must not create {stamp} — it is a named non-member of the stamp-writer allowlist"
    )


def test_ocx_lock_does_write_a_consent_stamp(arena: Arena) -> None:
    """A-29 — the positive half: without it, the negative tests above pass vacuously."""
    project = arena.projects / "stamps"
    matrix.write_project(project, _ENV_BLOCK_A)
    key_env = arena.env()
    matrix.run_lock(arena.ocx, project, key_env)
    key = matrix.shell_state(arena.ocx, project, key_env)["project_key"]
    assert matrix.stamp_dir(arena.ocx_home, key).joinpath("consent.json").is_file(), (
        "`ocx lock` is on the stamp-writer allowlist and MUST stamp — otherwise every negative stamp "
        "assertion in this module is unfalsifiable"
    )


# ---------------------------------------------------------------------------
# Tier 2 — `[shell]` config, enablement rungs, managed strip
# ---------------------------------------------------------------------------


def _write_config(arena: Arena, body: str) -> Path:
    config = arena.ocx_home / "config.toml"
    config.write_text(body, encoding="utf-8")
    return config


def test_shell_hook_false_in_a_config_tier_disables_the_hook(arena: Arena) -> None:
    """S-016 rung 4 — `[shell] hook = false`, with the deciding tier named."""
    _write_config(arena, "[shell]\nhook = false\n")
    state = matrix.shell_state(arena.ocx, arena.projects, arena.env())
    assert state["inert_reason"]["type"] == "hook_disabled"
    assert state["inert_reason"]["rung"] == "[shell] hook", f"got {state['inert_reason']}"
    assert state["inert_reason"]["tier"], "the deciding tier must be named, never hard-coded"


def test_ocx_no_hook_disables_the_hook_and_names_its_own_rung(arena: Arena) -> None:
    """S-015 rung 3 — `OCX_NO_HOOK` beats the config tier and says so."""
    _write_config(arena, "[shell]\nhook = true\n")
    state = matrix.shell_state(arena.ocx, arena.projects, arena.env(OCX_NO_HOOK="1"))
    assert state["inert_reason"] == {"type": "hook_disabled", "rung": "OCX_NO_HOOK"}


def test_a_non_boolean_ocx_no_hook_is_refused_naming_the_variable(arena: Arena) -> None:
    """S-015 edge — `OCX_NO_HOOK=maybe` is not a boolean: exit 78 naming the variable, never the value."""
    result = subprocess.run(
        [str(arena.ocx), "--offline", "--format", "json", "shell", "state"],
        cwd=str(arena.projects),
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(OCX_NO_HOOK="maybe"),
    )
    assert result.returncode == 78, (
        f"an unrecognised value must be refused (exit 78); got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "OCX_NO_HOOK" in result.stderr, result.stderr
    assert "maybe" not in result.stdout + result.stderr


def test_no_hook_suppresses_the_hook_in_the_startup_stream(arena: Arena) -> None:
    """S-014 rung 1 — `--no-hook` emits no hook, and PATH/completions are unaffected."""
    with_hook = subprocess.run(
        [str(arena.ocx), "--offline", "self", "activate", "--shell=bash", "--hook", "--no-completion"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
    )
    without = subprocess.run(
        [str(arena.ocx), "--offline", "self", "activate", "--shell=bash", "--no-hook", "--no-completion"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
    )
    assert with_hook.returncode == 0 and without.returncode == 0
    assert "--reconcile" in with_hook.stdout, (
        f"`--hook` must emit a body that calls --reconcile:\n{with_hook.stdout}"
    )
    assert "--reconcile" not in without.stdout, (
        f"`--no-hook` must emit no hook at all:\n{without.stdout}"
    )
    bin_dir = str(arena.ocx_home / "symlinks" / "ocx.sh" / "ocx" / "cli" / "current" / "content" / "bin")
    assert bin_dir in without.stdout, "the PATH prepend must be unaffected by the hook rung"


def test_a_project_shell_section_is_refused_at_parse(arena: Arena) -> None:
    """S-035 (a) / C-033 — `[shell]` can never come from an `ocx.toml`."""
    project = arena.projects / "shellish"
    project.mkdir()
    (project / "ocx.toml").write_text("[shell]\nhook = true\n", encoding="utf-8")
    matrix.write_lock(project)
    result = subprocess.run(
        [str(arena.ocx), "--offline", "status"],
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
    )
    assert result.returncode == 78, (
        f"a `[shell]` section in ocx.toml must be a hard parse error (exit 78); got {result.returncode}\n"
        f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    )
    assert "config.toml" in (result.stdout + result.stderr), (
        "the refusal must name config.toml so the user knows where the section belongs"
    )


def _acme_project(arena: Arena, name: str) -> Path:
    """A project whose only source is ``ocx.sh/acme`` — the org both grants below name.

    Unstamped on purpose: ``namespaces`` is the rung that consents without a
    stamp, so an inert verdict here is the grant's verdict and nothing else's.
    """
    project = arena.projects / name
    matrix.write_project(project, _ENV_BLOCK_A, tools_block='[tools]\nt = "ocx.sh/acme/tool:1"\n')
    matrix.write_lock(project, matrix.lock_tool("t", "ocx.sh/acme/tool"))
    return project


def _assert_grant_voided_and_file_survived(arena: Arena, project: Path) -> None:
    """The two halves a refused ``[shell.consent]`` owes, neither sufficient alone.

    ``matrix.shell_state`` raises unless the command exits 0, so reaching the
    assertions is itself the "the tier still loads" half — before ocx-sh/ocx#344
    both payloads below exited 78 and every ``ocx`` invocation on the host died
    on a file that is otherwise fine.

    * **The grant is gone.** ``no_stamp_no_grant`` with an empty
      ``namespaces_tested``: the refused table granted nothing and was not even
      consulted. Fail closed.
    * **The file still applies.** ``[shell] hook`` is the sibling key in the very
      same table, and it still decides the hook and names the tier that set it.
      Without this, a loader that ignored the whole file would satisfy the first
      half perfectly. The fleet sections the strip really protects
      (``[registries]``, ``[mirrors]``, ``[[trust.policy]]``) have no offline
      read-only surface here; they are pinned one layer down, on
      ``ConfigLoader::parse_config_stripping_refused_consent``.
    """
    state = matrix.shell_state(arena.ocx, project, arena.env())
    inert = state["inert_reason"]
    assert inert["type"] == "no_stamp_no_grant", (
        f"a refused consent table must grant NOTHING; got {inert}"
    )
    assert inert["namespaces_tested"] == [], (
        f"the refused table must not survive as a spec that gets tested; got {inert}"
    )
    hook = state["hook"]
    assert hook["rung"] == "[shell] hook" and hook["enabled"] == "on", (
        f"only the `consent` key is dropped — `[shell] hook` in the same file must still decide; got {hook}"
    )
    assert hook["tier"], f"the surviving tier must be named, never hard-coded; got {hook}"


def test_a_grammatically_invalid_namespaces_pattern_voids_the_grant_not_the_file(arena: Arena) -> None:
    """S-043 / ocx-sh/ocx#344 — a three-component pattern names a repository, not a source.

    ``ConsentScopeSpec`` refuses it. That refusal used to fail the whole config
    tier, which on a fleet-read ``config.toml`` dropped ``[registries]``,
    ``[mirrors]`` and ``[[trust.policy]]`` with it — a commit whose subject is a
    *narrowing* silently widening the effective posture on every host. The
    loader now re-parses with ``[shell.consent]`` removed and keeps the rest.

    The control arm is what makes the inert verdict mean something: spelled at
    source granularity the same pattern grants this same project, so "gone" is
    distinguishable from "never possible".
    """
    project = _acme_project(arena, "invalid-pattern")
    _write_config(arena, '[shell]\nhook = true\n[shell.consent]\nnamespaces = "ocx.sh/acme/team"\n')
    _assert_grant_voided_and_file_survived(arena, project)

    _write_config(arena, '[shell]\nhook = true\n[shell.consent]\nnamespaces = "ocx.sh/acme"\n')
    assert matrix.shell_state(arena.ocx, project, arena.env())["inert_reason"]["type"] != "no_stamp_no_grant", (
        "control: at source granularity the same pattern must grant — otherwise the arm above proves nothing"
    )


def test_an_unknown_key_inside_the_consent_table_voids_the_grant_it_appears_in(arena: Arena) -> None:
    """C-029 carve-out — an unknown NARROWING key refuses the table rather than widening it.

    ``future_narrowing`` sits beside an ``include`` that on its own grants this
    project, so reading the table without the key ocx does not understand would
    *widen* trust — the one direction fleet forward-compat must not take, and
    why ``ShellConsent``/``ConsentScopeSpec`` carry ``deny_unknown_fields``. The
    refusal costs the grant; since ocx-sh/ocx#344 it no longer costs the file.

    The ``include`` is the discriminator: a loader that merely *ignored* the
    unknown key would grant here, so the inert verdict cannot be satisfied by a
    spec that never matched anything. The control arm removes the key alone and
    shows that same include granting.
    """
    project = _acme_project(arena, "unknown-key")
    _write_config(
        arena,
        '[shell]\nhook = true\n[shell.consent]\n'
        'namespaces = { include = ["ocx.sh/acme"], future_narrowing = ["x"] }\n',
    )
    _assert_grant_voided_and_file_survived(arena, project)

    _write_config(arena, '[shell]\nhook = true\n[shell.consent]\nnamespaces = { include = ["ocx.sh/acme"] }\n')
    assert matrix.shell_state(arena.ocx, project, arena.env())["inert_reason"]["type"] != "no_stamp_no_grant", (
        "control: the include alone must grant — otherwise the refusal arm above proves nothing"
    )


def test_a_carve_out_beats_coverage_at_source_granularity(arena: Arena) -> None:
    """S-043 — an ``exclude`` subtracts an org another tier (or the same one) included.

    The include is spelled org by org: there is no whole-registry pattern to
    carve out of (ocx-sh/ocx#344 — that spelling voided the grant's only bound,
    publisher identity, on any host where anyone can register).
    """
    _write_config(
        arena,
        '[shell.consent]\nnamespaces = { include = ["ocx.sh/acme", "ocx.sh/acme-compromised"], '
        'exclude = ["ocx.sh/acme-compromised"] }\n',
    )
    good = arena.projects / "good"
    matrix.write_project(good, _ENV_BLOCK_A, tools_block='[tools]\nt = "ocx.sh/acme/tool:1"\n')
    matrix.write_lock(good, matrix.lock_tool("t", "ocx.sh/acme/tool"))
    bad = arena.projects / "bad"
    matrix.write_project(bad, _ENV_BLOCK_A, tools_block='[tools]\nt = "ocx.sh/acme-compromised/tool:1"\n')
    matrix.write_lock(bad, matrix.lock_tool("t", "ocx.sh/acme-compromised/tool"))

    assert matrix.shell_state(arena.ocx, good, arena.env())["inert_reason"]["type"] != "no_stamp_no_grant"
    assert matrix.shell_state(arena.ocx, bad, arena.env())["inert_reason"]["type"] == "no_stamp_no_grant", (
        "an exclude must subtract an org the same spec included"
    )


# ---------------------------------------------------------------------------
# Tier 2 — coexistence with direnv / mise
# ---------------------------------------------------------------------------


def test_direnv_live_for_this_directory_yields_the_project_scope(arena: Arena) -> None:
    """S-017 / C-049 — `DIRENV_DIR` naming this project: global only, one info line."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    # The format `shell::coexistence::detect` compares against: a bare path.
    env = arena.env(DIRENV_DIR=str(project.resolve()))

    emitted = _second_prompt(arena, project, env)
    assert emitted.returncode == 0
    assert "export WP14_CONST=" not in emitted.stdout, (
        f"the project scope must be yielded, not applied:\n{emitted.stdout}"
    )
    assert "direnv manages this directory" in emitted.stdout, (
        f"one info line must name direnv and the live signal:\n{emitted.stdout}"
    )
    state = matrix.shell_state(arena.ocx, project, env)
    assert state["inert_reason"]["type"] == "yielded_to"
    assert state["yielded_to"], "the yield must be reported with its evidence"


def test_direnv_yields_for_the_dash_prefixed_dir_real_direnv_exports(arena: Arena) -> None:
    """S-017 against the value real direnv actually sets, not the one the code assumes.

    `direnv version 2.35.0` exports ``DIRENV_DIR=-/abs/path``. Every other test
    in this section feeds the bare path, which is the only spelling
    ``coexistence::detect`` recognises — so without this row the yield looks
    covered while never firing in the field.
    """
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    env = arena.env(DIRENV_DIR="-" + str(project.resolve()))

    emitted = _second_prompt(arena, project, env)
    assert emitted.returncode == 0
    assert "direnv manages this directory" in emitted.stdout, (
        f"a real direnv session must be observed as live:\n{emitted.stdout}"
    )


def test_direnv_naming_a_different_directory_does_not_yield(arena: Arena) -> None:
    """S-020 — direnv is active for some ancestor, not for this project."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    elsewhere = arena.projects / "elsewhere"
    elsewhere.mkdir()

    emitted = matrix.reconcile(arena.ocx, "bash", project, arena.env(DIRENV_DIR="-" + str(elsewhere.resolve())))
    assert "export WP14_CONST='alpha'" in emitted.stdout, (
        f"a DIRENV_DIR naming a DIFFERENT directory must be treated as absent:\n{emitted.stdout}"
    )


def test_an_envrc_on_disk_without_a_live_direnv_does_not_yield(arena: Arena) -> None:
    """S-019 — a config file is evidence of someone else's workflow, not of a live hook."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    (project / ".envrc").write_text("use nix\n", encoding="utf-8")
    (project / "mise.toml").write_text("[tools]\n", encoding="utf-8")
    (project / ".tool-versions").write_text("nodejs 20\n", encoding="utf-8")

    emitted = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    assert "export WP14_CONST='alpha'" in emitted.stdout, (
        f"yielding to a file on disk would leave the project managed by nobody:\n{emitted.stdout}"
    )


def test_both_direnv_and_mise_live_produce_one_line_each(arena: Arena) -> None:
    """S-018 / A-37 — the two checks are independent `if`s; an `elif` suppresses the second line."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    env = arena.env(DIRENV_DIR=str(project.resolve()), MISE_SHELL="bash")

    emitted = _second_prompt(arena, project, env)
    assert "direnv manages this directory" in emitted.stdout, f"missing direnv line:\n{emitted.stdout}"
    assert "mise manages this directory" in emitted.stdout, f"missing mise line:\n{emitted.stdout}"


def test_mise_alone_yields_the_project_scope(arena: Arena) -> None:
    """S-018 — `MISE_SHELL` on its own is a live session signal."""
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    emitted = _second_prompt(arena, project, arena.env(MISE_SHELL="bash"))
    assert "export WP14_CONST=" not in emitted.stdout
    assert "mise manages this directory" in emitted.stdout


# ---------------------------------------------------------------------------
# Tier 2 — `ocx clean` against a real state/projects tree
# ---------------------------------------------------------------------------


def test_clean_retains_an_env_only_projects_stamp_and_collects_a_dead_one(arena: Arena) -> None:
    """S-033 — (a) `[env]`-only project retained; (b) a dead stamp collected; (c) the sweep says so.

    (c) is not decoration. ``CleanResult.consent`` exists so that "a real ``ocx
    clean`` never revokes consent silently", and every other assertion here is
    about the filesystem — all of them pass against a report that never
    mentions the sweep at all.
    """
    alive = arena.projects / "alive"
    matrix.write_project(alive, _ENV_BLOCK_A)
    matrix.run_lock(arena.ocx, alive, arena.env())
    alive_key = matrix.shell_state(arena.ocx, alive, arena.env())["project_key"]
    (alive / "ocx.lock").unlink()  # the `[env]`-only shape: a stamp, and no ledger entry
    assert matrix.stamp_dir(arena.ocx_home, alive_key).is_dir()

    dead = arena.projects / "dead"
    matrix.write_project(dead, _ENV_BLOCK_A)
    matrix.run_lock(arena.ocx, dead, arena.env())
    dead_key = matrix.shell_state(arena.ocx, dead, arena.env())["project_key"]
    dead_stamp = matrix.stamp_dir(arena.ocx_home, dead_key)
    assert dead_stamp.is_dir()
    shutil.rmtree(dead)

    dry = subprocess.run(
        [str(arena.ocx), "--offline", "--format", "json", "clean", "--dry-run", "--force"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
        cwd=str(arena.projects),
    )
    assert dry.returncode == 0, f"clean --dry-run must succeed; stderr:\n{dry.stderr}"
    assert dead_stamp.is_dir(), "`--dry-run` must delete NOTHING"
    assert matrix.stamp_dir(arena.ocx_home, alive_key).is_dir()
    # The sweep must PREVIEW the revocation, not merely perform it. Every other
    # assertion in this test is about a side effect on disk, and a `clean` whose
    # report dropped the swept stamps on the floor satisfies all of them while
    # leaving `--dry-run` silent about the one change a user would want to stop.
    # Compared by key rather than by path bytes: the stamp directory's name IS
    # the key, so this cannot fail on a non-canonical `$OCX_HOME`.
    previewed = [row for row in json.loads(dry.stdout)["items"] if row["kind"] == "consent"]
    assert [Path(row["path"]).name for row in previewed] == [dead_key], (
        f"`--dry-run` must name the stamp it would sweep; got {dry.stdout!r}"
    )
    assert previewed[0]["status"] == "would_delete", previewed

    swept = subprocess.run(
        [str(arena.ocx), "--offline", "clean", "--force"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
        cwd=str(arena.projects),
    )
    assert swept.returncode == 0, f"clean must succeed; stderr:\n{swept.stderr}"
    assert matrix.stamp_dir(arena.ocx_home, alive_key).is_dir(), (
        "an `[env]`-only project's stamp has no ledger entry and must still be RETAINED"
    )
    assert not dead_stamp.exists(), "a stamp whose recorded project_dir is gone must be COLLECTED"
    # Plain is the default format and therefore the one a human actually reads,
    # so the row has to be there too — not only under `--format json`.
    reported = [line for line in swept.stdout.splitlines() if dead_key in line]
    assert len(reported) == 1 and reported[0].split()[0] == "consent", (
        f"the real sweep must report the stamp it revoked as a `consent` row; got {swept.stdout!r}"
    )


# ---------------------------------------------------------------------------
# Tier 2 — `ocx shell state` is a diagnostic, never a stream
# ---------------------------------------------------------------------------


#: Strips SGR sequences from a captured stream. Under ``--color always`` the
#: theme puts its own escape in front of every heading, so a ``startswith``
#: over the raw bytes would answer about ``\x1b[`` instead of about the text
#: and pass on an injected ``export`` line forever.
_ANSI = re.compile(r"\x1b\[[0-9;]*m")


@pytest.mark.parametrize("shell", ("sh", "bash", "zsh", "fish"))
@pytest.mark.parametrize(
    ("root", "sub"),
    (
        ((), ()),
        ((), ("--verbose",)),
        (("--color", "always"), ()),
        (("--color", "always"), ("--verbose",)),
    ),
    ids=("default", "verbose", "colour", "colour-verbose"),
)
def test_shell_state_output_is_never_eval_able(
    shell: str, root: tuple[str, ...], sub: tuple[str, ...], arena: Arena
) -> None:
    """C-050 — no line of `ocx shell state` may be valid export/set syntax, at either detail tier, coloured or not.

    ``--color always`` is a distinct arm rather than a stylistic variant: the
    property is about the bytes a user can put on a clipboard, and colour
    changes those bytes. The escapes are stripped before the check, and the
    colour arms are paired with a positive control below so "stripped" cannot
    quietly mean "emptied".
    """
    shell_abs = _require(shell)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    # `--color` is a root flag and precedes the subcommand; `--verbose` is the
    # subcommand's own and follows it.
    argv = [str(arena.ocx), "--offline", *root, "shell", "state", *sub]
    plain = subprocess.run(
        argv,
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(shell_abs),
    )
    assert plain.returncode == 0, f"argv={argv}\nstderr:\n{plain.stderr}"
    assert plain.stdout.strip(), f"argv={argv}: the diagnostic printed nothing at all"
    if root:
        assert _ANSI.search(plain.stdout), (
            f"argv={argv}: `--color always` emitted no escape sequence, so the stripped-then-checked "
            "arms below are indistinguishable from the uncoloured ones"
        )
    for line in plain.stdout.splitlines():
        stripped = _ANSI.sub("", line).strip()
        assert not stripped.startswith(("export ", "set -gx ", "set -x ", "$env:", "$env.", "set E:")), (
            f"`ocx shell state` emitted an eval-able line: {line!r}"
        )
    assert "WP14_CONST=" not in _ANSI.sub("", plain.stdout).replace(" ", "")


def test_shell_state_verbose_is_a_rendering_tier_not_a_payload(arena: Arena) -> None:
    """`--verbose` trims the human default only; the structured report is complete either way.

    Both halves are asserted: the JSON documents are byte-equal with and
    without the flag, **and** the human default genuinely omits what the
    verbose tier carries — without the second half a rendering that trimmed
    nothing would satisfy the first.
    """
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    env = arena.env()

    def run(*extra: str) -> subprocess.CompletedProcess[str]:
        result = subprocess.run(
            [str(arena.ocx), "--offline", *extra],
            cwd=str(project),
            capture_output=True,
            check=False,
            text=True,
            env=env,
        )
        assert result.returncode == 0, f"{extra}: exited {result.returncode}\nstderr:\n{result.stderr}"
        return result

    bare_json = json.loads(run("--format", "json", "shell", "state").stdout)
    verbose_json = json.loads(run("--format", "json", "shell", "state", "--verbose").stdout)
    assert bare_json == verbose_json, "`--verbose` must not change the structured payload"
    # No carrier in this shell: the execution state reports `absent` and is still a structured field.
    for key in ("watch_set", "carrier_bytes", "priors", "hook", "project_key"):
        assert key in bare_json, f"the structured report must carry {key!r}: {sorted(bare_json)}"

    default_text = run("shell", "state").stdout
    verbose_text = run("shell", "state", "--verbose").stdout
    for section in ("watch set:", "carrier:", "execution state:"):
        assert section in verbose_text, f"`--verbose` must carry {section!r}:\n{verbose_text}"
        assert section not in default_text, f"the default rendering must not carry {section!r}:\n{default_text}"


def test_shell_state_runs_no_background_update_check(arena: Arena) -> None:
    """C-050 — `Shell::State` is on `should_check_for_update`'s skip list.

    The negative assertion is paired with a **positive control** on a command
    that is *not* on the skip list. Without it, a renamed log line would make the
    negative pass forever while the diagnostic quietly started doing background
    work again — a green indistinguishable from the check never running.
    """
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    env = arena.env()
    env["OCX_DEFAULT_REGISTRY"] = "127.0.0.1:1"  # any real contact would fail loudly

    diagnostic = subprocess.run(
        [str(arena.ocx), "-l", "debug", "shell", "state"],
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=env,
        timeout=60,
    )
    control = subprocess.run(
        [str(arena.ocx), "-l", "debug", "status"],
        cwd=str(project),
        capture_output=True,
        check=False,
        text=True,
        env=env,
        timeout=60,
    )
    assert diagnostic.returncode == 0, f"shell state must exit 0 with no network; stderr:\n{diagnostic.stderr}"
    assert "Update check" in control.stderr, (
        "positive control: a command OUTSIDE the skip list must reach the update-check path, or the "
        f"negative assertion below is unfalsifiable.\nstderr:\n{control.stderr}"
    )
    assert "Update check" not in diagnostic.stderr, (
        f"the diagnostic path must do no background update work:\n{diagnostic.stderr}"
    )


# ---------------------------------------------------------------------------
# Tier 2 — C-045: no emitted snippet calls bare `ocx`
# ---------------------------------------------------------------------------


# C-045 is violated by one shipped arm, pinned as a strict xfail below rather
# than dropped, so fixing it turns this row red until the marker goes.
#
# The elvish entry is gone because the arm is fixed, not because the pin was
# tidied away: its global-env line now probes `?(test -x '<path>')` and calls the
# resolved absolute binary. It had to be — elvish gained an `ocx` wrapper, and
# `has-external ocx` is a name lookup that finds a function.
_BARE_OCX_XFAIL = {
    "nushell": (
        "SHIPPED C-045 VIOLATION in `ENV_NU`/the nushell activation stream — it emits "
        "`if (which ocx | length) > 0 { try { let _ocx_json = (ocx --format json --global env ...` , "
        "two bare `ocx` calls, and nushell CAN shadow an external with `def ocx`."
    ),
}


@pytest.mark.parametrize("shell", matrix.ALL_SHELLS)
def test_no_emitted_snippet_calls_bare_ocx(shell: str, arena: Arena, request: pytest.FixtureRequest) -> None:
    """C-045 — the wrapper is named `ocx`, so a bare call would run the wrapper inside `$( )`.

    The detector strips every occurrence of the resolved absolute path first, so
    the path's own trailing `ocx` cannot match itself.
    """
    if shell in _BARE_OCX_XFAIL:
        request.node.add_marker(pytest.mark.xfail(strict=True, reason=_BARE_OCX_XFAIL[shell]))
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    startup = subprocess.run(
        [str(arena.ocx), "--offline", "self", "activate", f"--shell={shell}", "--hook", "--no-completion"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
    )
    assert startup.returncode == 0, f"{shell}: self activate must exit 0; stderr:\n{startup.stderr}"
    reconciled = matrix.reconcile(arena.ocx, shell, project, arena.env())
    for label, stream in (("startup", startup.stdout), ("reconcile", reconciled.stdout)):
        assert stream.strip(), f"{shell}: the {label} stream must be non-empty, or this check is vacuous"
        _assert_no_bare_ocx_call(stream, str(arena.ocx), f"{shell}/{label}")


_BARE_OCX = re.compile(r"(?:^|[;&|(`$\s])ocx(?=[\s;&|)']|$)", re.MULTILINE)
# The wrapper's own DEFINITION names `ocx` and is not a call — every arm that has
# a wrapper must contain exactly this line, so a detector that flagged it would
# be red on correct output in every arm.
_OCX_DEFINITION = re.compile(r"(?:function|def|fn)\s+ocx\b|^\s*ocx\s*\(\s*\)", re.MULTILINE)
# Any absolute (or otherwise slash-bearing) invocation of the binary. Scrubbed
# first so a resolved path's own trailing `ocx` cannot match itself — a detector
# that matches its own subject measures nothing.
_PATHED_OCX = re.compile(r"[^\s'\"]*/ocx(?:\.exe)?\b")


def _assert_no_bare_ocx_call(stream: str, absolute: str, label: str) -> None:
    """The C-045 detector, factored out so its red state is demonstrable."""
    scrubbed = _PATHED_OCX.sub("<OCX>", stream.replace(absolute, "<OCX>"))
    scrubbed = _OCX_DEFINITION.sub("<OCX-WRAPPER-DEF>", scrubbed)
    match = _BARE_OCX.search(scrubbed)
    assert match is None, (
        f"{label}: the emitted stream calls bare `ocx` at offset {match.start() if match else -1} — "
        f"the wrapper would be invoked inside a command substitution:\n{scrubbed}"
    )


def test_the_bare_ocx_detector_reds_on_a_bare_call(arena: Arena) -> None:
    """Both colours of the C-045 detector, on inputs this file controls."""
    absolute = str(arena.ocx)
    # Green: every call goes through the resolved absolute path.
    _assert_no_bare_ocx_call(f'eval "$("{absolute}" self activate --reconcile)"', absolute, "green")
    # Red: the exact regression C-045 names.
    with pytest.raises(AssertionError, match="calls bare `ocx`"):
        _assert_no_bare_ocx_call('eval "$(ocx self activate --reconcile)"', absolute, "red")


# ---------------------------------------------------------------------------
# Tier 3 — a real pty, a real prompt
# ---------------------------------------------------------------------------


def test_a_real_bash_prompt_hook_applies_on_cd(arena: Arena) -> None:
    """S-001 tier 3 — the hook itself fires. Nothing one tier down can prove this."""
    shell_abs = _require("bash")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"
    env["PS1"] = ""

    output = matrix.pty_session(
        [shell_abs, "--norc", "-i"],
        [
            f'eval "$("{arena.ocx}" --offline self activate --shell=bash --hook --no-completion)"',
            f"cd '{project}'",
            'printf "%s\\n" "@@const@@${WP14_CONST-__OCX_ABSENT__}"',
        ],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    assert found.get("const") == "alpha", (
        "the bash prompt hook must reconcile on `cd` with no explicit reconcile call.\n"
        f"pty transcript:\n{output}"
    )


def test_a_real_bash_prompt_hook_preserves_the_previous_exit_status(arena: Arena) -> None:
    """C-043 — `$?` survives the hook, or every shell prompt lies about the last command."""
    shell_abs = _require("bash")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"
    env["PS1"] = ""

    output = matrix.pty_session(
        [shell_abs, "--norc", "-i"],
        [
            f'eval "$("{arena.ocx}" --offline self activate --shell=bash --hook --no-completion)"',
            f"cd '{project}'",
            "(exit 42)",
            'printf "%s\\n" "@@status@@$?"',
        ],
        cwd=arena.projects,
        env=env,
    )
    assert matrix.probes(output).get("status") == "42", (
        f"the hook must not clobber $?\npty transcript:\n{output}"
    )


def test_path_does_not_grow_across_prompts_in_a_real_bash_session(arena: Arena) -> None:
    """S-039 tier 3 — the prompt loop itself, not a scripted eval."""
    shell_abs = _require("bash")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"
    env["PS1"] = ""

    output = matrix.pty_session(
        [shell_abs, "--norc", "-i"],
        [
            f'eval "$("{arena.ocx}" --offline self activate --shell=bash --hook --no-completion)"',
            f"cd '{project}'",
            'printf "%s\\n" "@@p1@@$PATH"',
            "true",
            "true",
            "true",
            'printf "%s\\n" "@@p4@@$PATH"',
        ],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    assert found.get("p1"), f"the first probe must run\npty transcript:\n{output}"
    assert str(project / "binA") in matrix.path_segments(found["p1"])
    assert found.get("p4") == found["p1"], (
        f"PATH grew across prompts: {found.get('p4')!r} != {found['p1']!r}\npty transcript:\n{output}"
    )


def test_a_global_lock_change_reaches_the_next_prompt_of_a_real_bash_session(arena: Arena) -> None:
    """S-004 tier 3 — the owner's headline criterion, at a real prompt in the SAME shell."""
    shell_abs = _require("bash")
    global_toml = arena.ocx_home / "ocx.toml"
    global_toml.write_text('[env]\nWP14_GLOBAL = "before"\n', encoding="utf-8")
    locked = subprocess.run(
        [str(arena.ocx), "--offline", "--global", "lock"],
        capture_output=True,
        check=False,
        text=True,
        env=arena.env(),
        cwd=str(arena.projects),
    )
    assert locked.returncode == 0, f"global lock must succeed; stderr:\n{locked.stderr}"
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"
    env["PS1"] = ""

    output = matrix.pty_session(
        [shell_abs, "--norc", "-i"],
        [
            f'eval "$("{arena.ocx}" --offline self activate --shell=bash --hook --no-completion)"',
            'printf "%s\\n" "@@before@@${WP14_GLOBAL-__OCX_ABSENT__}"',
            f"printf '[env]\\nWP14_GLOBAL = \"after\"\\n' > '{global_toml}'",
            f'"{arena.ocx}" --offline --global lock >/dev/null 2>&1',
            "true",
            'printf "%s\\n" "@@after@@${WP14_GLOBAL-__OCX_ABSENT__}"',
        ],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    assert found.get("before") == "before", f"the fixture must apply first\npty transcript:\n{output}"
    assert found.get("after") == "after", (
        "a global-toolchain change must be visible at the NEXT PROMPT of the SAME shell, with no "
        f"re-source and no new terminal\npty transcript:\n{output}"
    )


def test_a_project_entered_mid_session_keeps_being_watched(arena: Arena) -> None:
    """#347 tier 3 — the owner's sequence: edit a project you are already in.

    The gate is **baked at emission time**: ``hook::registration`` writes one
    ``-nt`` term per watch path into the hook body at shell start, and that
    frozen list decides whether ocx is invoked at all. A shell that started
    outside this project therefore carries a gate with no term for its
    ``ocx.toml`` or ``ocx.lock`` — so the ``cd`` composes the project correctly
    (the ``$PWD`` term fires) and then **nothing about that project is ever
    watched again**. Editing it, or running ``ocx add``, reaches no prompt at
    all until the user leaves the directory and comes back.

    The fix re-emits the hook body when the watch **set** changes, so the prompt
    after the ``cd`` gates on the set the ``cd`` discovered.

    Red state, verified rather than assumed: revert
    ``hook::redefinition``'s emission in ``run_reconcile`` and ``after`` reads
    ``before`` — the environment the ``cd`` applied, frozen for the shell's life.
    """
    shell_abs = _require("bash")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"
    env["PS1"] = ""

    output = matrix.pty_session(
        [shell_abs, "--norc", "-i"],
        [
            f'eval "$("{arena.ocx}" --offline self activate --shell=bash --hook --no-completion)"',
            # The shell starts OUTSIDE the project and walks in, which is what
            # leaves the baked gate blind to it.
            f"cd '{project}'",
            'printf "%s\\n" "@@before@@${WP14_CONST-__OCX_ABSENT__}"',
            f"""printf '[env]\\nWP14_CONST = "after"\\n' > '{project}/ocx.toml'""",
            f'"{arena.ocx}" --offline lock >/dev/null 2>&1',
            "true",
            'printf "%s\\n" "@@after@@${WP14_CONST-__OCX_ABSENT__}"',
        ],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    # Non-vacuity: without this the `after` assertion would pass on a shell
    # where the reconciler never ran at all.
    assert found.get("before") == "alpha", (
        f"the `cd` must apply the project first, or this test asserts nothing\npty transcript:\n{output}"
    )
    assert found.get("after") == "after", (
        "a change to the project the shell is ALREADY IN must reach the next prompt, with no "
        f"`cd` round trip\npty transcript:\n{output}"
    )


def test_a_real_pwsh_prompt_hook_applies_on_cd(arena: Arena) -> None:
    """S-001 tier 3, PowerShell arm — the wrapped `prompt` function fires."""
    shell_abs = _require("pwsh")
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"

    output = matrix.pty_session(
        [shell_abs, "-NoProfile", "-NoLogo"],
        [
            f'Invoke-Expression (& "{arena.ocx}" --offline self activate --shell=pwsh --hook --no-completion | Out-String)',
            f"Set-Location -LiteralPath '{project}'",
            'if (Test-Path env:WP14_CONST) { Write-Output ("@@const@@" + $env:WP14_CONST) } else { Write-Output "@@const@@__OCX_ABSENT__" }',
        ],
        cwd=arena.projects,
        env=env,
    )
    assert matrix.probes(output).get("const") == "alpha", (
        f"the pwsh prompt hook must reconcile on Set-Location\npty transcript:\n{output}"
    )


def _hook_session_recipe(shell: str, arena: Arena) -> tuple[list[str], str, str, str]:
    """``(argv after the interpreter, install line, cd verb, delete line)`` for a live hook shell."""
    ocx = arena.ocx
    if shell == "fish":
        install = f'"{ocx}" --offline self activate --shell=fish --hook --no-completion | source'
        return ["--no-config", "-i"], install, "cd", "rm -f {victims}"
    if shell == "pwsh":
        install = f'Invoke-Expression (& "{ocx}" --offline self activate --shell=pwsh --hook --no-completion | Out-String)'
        return ["-NoProfile", "-NoLogo"], install, "Set-Location", "Remove-Item -Force {victims}"
    install = f'eval "$("{ocx}" --offline self activate --shell={shell} --hook --no-completion)"'
    argv = ["--norc", "-i"] if shell == "bash" else ["--no-rcs", "-i"]
    return argv, install, "cd", "rm -f {victims}"


def _split_marker_probe(shell: str, label: str, name: str) -> str:
    """Print ``@@label@@<value or ABSENT>`` with the marker split, so a redrawn echo never claims a label."""
    if shell == "pwsh":
        return (
            f'$v = if (Test-Path env:{name}) {{ (Get-Item env:{name}).Value }} else {{ "{matrix.ABSENT}" }}; '
            f'Write-Output ("@" + "@{label}@" + "@" + $v)'
        )
    if shell == "fish":
        return (
            f"if set -q {name}; printf '%s\\n' \"@\"\"@{label}@\"\"@${name}\"; "
            f"else; printf '%s\\n' \"@\"\"@{label}@\"\"@{matrix.ABSENT}\"; end"
        )
    return f'printf "%s\\n" "@""@{label}@""@${{{name}-{matrix.ABSENT}}}"'


@pytest.mark.parametrize("victims", ("ocx.toml ocx.lock", "ocx.toml", "ocx.lock"))
@pytest.mark.parametrize("shell", ("bash", "zsh", "fish", "pwsh"))
def test_deleting_the_project_files_mid_session_reverts_at_the_next_prompt_in_every_hook_shell(
    shell: str, victims: str, arena: Arena
) -> None:
    """B-1 presence gate, live per hook shell: removing a watched project file reverts its values with no `cd`.

    The gate's `-nt stamp` test is false for a vanished file, so only the presence term the hook
    now carries (bash, zsh, fish, pwsh) can notice. Each shell runs its own hook on a real pty.
    """
    shell_abs = _require(shell)
    argv, install, cd_verb, delete = _hook_session_recipe(shell, arena)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()
    settle = "$null = $true" if shell == "pwsh" else "true"
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"

    output = matrix.pty_session(
        [shell_abs, *argv],
        [
            install,
            f"{cd_verb} '{project}'",
            _split_marker_probe(shell, "before", "WP14_CONST"),
            delete.format(victims=", ".join(victims.split()) if shell == "pwsh" else victims),
            settle,
            _split_marker_probe(shell, "after", "WP14_CONST"),
        ],
        cwd=arena.projects,
        env=env,
        controlling_tty=shell == "fish",
    )
    found = matrix.probes(output)
    ctx = f"\npty transcript:\n{output}"
    assert found.get("before") == "alpha", f"{shell}: fixture: the hook must apply the project first{ctx}"
    assert found.get("after") == matrix.ABSENT, (
        f"{shell}: deleting {victims} must revert the project at the next prompt{ctx}"
    )


@pytest.mark.parametrize(
    "directory",
    ("plain", "back\\slash", "\u0451", "astral-\U0001f600", "\u4e2d\u6587", "\u65e5\u672c\u8a9e", "\ud55c\uad6d\uc5b4"),
)
def test_pwsh_hook_stays_quiet_when_a_watched_path_contains_a_backslash(directory: str, arena: Arena) -> None:
    """A watched file whose path holds a backslash or a non-ASCII char must read as present.

    Otherwise pwsh reconciles at every prompt.

    The reconcile checkpoint rewrites ``$global:__ocxStamp``, so an unchanged stamp across idle
    prompts means the gate stayed shut. The plain directory is the control for that signal.
    """
    shell_abs = _require("pwsh")
    argv, install, _, _ = _hook_session_recipe("pwsh", arena)
    config = arena.scripts / directory / "config.toml"
    config.parent.mkdir(parents=True)
    config.write_text("", encoding="utf-8")
    env = arena.env(shell_abs)
    env["TERM"] = "dumb"
    env["OCX_CONFIG"] = str(config)

    def stamp(label: str) -> str:
        return f'Write-Output ("@" + "@{label}@" + "@" + $global:__ocxStamp.Ticks)'

    output = matrix.pty_session(
        [shell_abs, *argv],
        [install, "$null = $true", stamp("first"), "$null = $true", "$null = $true", stamp("second")],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    ctx = f"\npty transcript:\n{output}"
    assert found.get("first", "").isdigit(), f"fixture: the hook must have stamped a reconcile{ctx}"
    assert found.get("second") == found["first"], (
        f"idle prompts must not reconcile with a config under {directory!r}: the stamp moved{ctx}"
    )


@pytest.mark.parametrize("tool", ("starship", "oh-my-zsh", "powerlevel10k"))
def test_prompt_hook_coexists_with_a_third_party_prompt_framework(tool: str, arena: Arena) -> None:
    """S-001 / C-043 — append-only registration must survive a foreign prompt owner.

    The framework installs its own prompt machinery **first**; ocx's
    registration then appends to `PROMPT_COMMAND` / `precmd_functions` rather
    than replacing it. Both properties are asserted: the reconcile still fires,
    and `$?` still reaches the user's own prompt.

    Neither shell-zoo image ships any of the three, so this skips there with the
    directories it probed named — a **WP-18 shell-zoo-refresh** item, not a
    silently dropped row.
    """
    location = _locate_prompt_tool(tool)
    shell = "bash" if tool == "starship" else "zsh"
    shell_abs = _require(shell)
    project = _locked_project(arena, "alpha", _ENV_BLOCK_A)
    (project / "binA").mkdir()

    env = arena.env(shell_abs)
    env["TERM"] = "xterm-256color"
    if tool == "starship":
        preamble = ['eval "$(starship init bash)"']
        launch = [shell_abs, "--norc", "-i"]
    elif tool == "oh-my-zsh":
        env["ZSH"] = location
        env["ZSH_DISABLE_COMPFIX"] = "true"
        # The periodic update prompt ("Would you like to update? [Y/n]") reads
        # the next typed line, which here is the `eval "$(ocx self activate)"`
        # — on a host whose omz stamp is older than 13 days the hook never
        # installs and the assertion below reads `__OCX_ABSENT__`.
        env["DISABLE_AUTO_UPDATE"] = "true"
        preamble = ["ZSH_THEME=''", 'source "$ZSH/oh-my-zsh.sh"']
        launch = [shell_abs, "--no-rcs", "-i"]
    else:
        preamble = [f"source '{location}/powerlevel10k.zsh-theme'"]
        launch = [shell_abs, "--no-rcs", "-i"]

    output = matrix.pty_session(
        launch,
        [
            *preamble,
            f'eval "$("{arena.ocx}" --offline self activate --shell={shell} --hook --no-completion)"',
            f"cd '{project}'",
            "(exit 42)",
            'printf "%s\\n" "@@status@@$?"',
            'printf "%s\\n" "@@const@@${WP14_CONST-__OCX_ABSENT__}"',
        ],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    assert found.get("const") == "alpha", (
        f"ocx's hook must still reconcile with {tool} owning the prompt\npty transcript:\n{output}"
    )
    assert found.get("status") == "42", (
        f"$? must survive both hooks with {tool} installed\npty transcript:\n{output}"
    )


# Per arm: how to launch it, how to source the activation, how the shell spells
# `cd` and a probe — and the **clobber**: a prompt owner assigning the
# registration slot wholesale instead of appending to it.
#
# Every probe builds its `@@label@@` marker by concatenation rather than writing
# it out. `matrix.probes` resolves a label by last occurrence and takes the last
# match on each line, which handles one probe per session — the shell echoes the
# command, then prints the value, both on one line. It does **not** survive four
# probes on a pwsh pty: PSReadLine redraws earlier command lines as the
# transcript scrolls, so an old echo reappears *after* a newer value and
# overwrites the label with the fixture's own source text. Observed directly —
# the pwsh arm read `pre == '__OCX_ABSENT__" }'` on a session whose transcript
# also carried `@@pre@@alpha`. Split, the echo carries no `@@` pair at all, so
# only real output can ever claim a label.
#
# The clobber is written out rather than driven by a real framework on purpose.
# oh-my-zsh registers through `add-zsh-hook`, which **appends** — observed
# directly on a zsh whose `precmd_functions` after a late
# `source $ZSH/oh-my-zsh.sh` read
# `[_defer_async_git_register __ocx_prompt_hook _omz_async_request …]`, our entry
# still in it. So a late-loaded oh-my-zsh is *not* an instance of this defect,
# and a row that loaded it and asserted a repair would be green for the wrong
# reason. starship and powerlevel10k were not installed on the host this was
# checked on, so neither is claimed either way here — which is the point: what
# #347 is about is the **assigning** form, `PROMPT_COMMAND=<theirs>`,
# `precmd_functions=(<theirs>)`, `function global:prompt {…}`, whoever writes it.
# That is what each `clobber` below is, and no coexistence row covers it — those
# rows load the framework *first* and assert ocx appends around it.
_CLOBBER_ARMS: dict[str, dict[str, str]] = {
    "bash": {
        "launch": "--norc -i",
        "term": "dumb",
        "activate": 'eval "$("{ocx}" --offline self activate --shell=bash --hook --no-completion)"',
        "clobber": "__ocx_fw_prompt() { :; }; PROMPT_COMMAND=__ocx_fw_prompt",
        "cd": "cd '{project}'",
        "settle": "true",
        "probe": 'printf "%s\\n" "@""@{label}@""@${{WP14_CONST-__OCX_ABSENT__}}"',
    },
    "zsh": {
        "launch": "--no-rcs -i",
        "term": "xterm-256color",
        "activate": 'eval "$("{ocx}" --offline self activate --shell=zsh --hook --no-completion)"',
        "clobber": "__ocx_fw_prompt() { :; }; precmd_functions=(__ocx_fw_prompt)",
        "cd": "cd '{project}'",
        "settle": "true",
        "probe": 'printf "%s\\n" "@""@{label}@""@${{WP14_CONST-__OCX_ABSENT__}}"',
    },
    "pwsh": {
        "launch": "-NoProfile -NoLogo",
        "term": "dumb",
        "activate": 'Invoke-Expression (& "{ocx}" --offline self activate --shell=pwsh --hook --no-completion | Out-String)',
        "clobber": 'function global:prompt { "FW> " }',
        "cd": "Set-Location -LiteralPath '{project}'",
        "settle": "$null = $true",
        "probe": (
            '$v = if (Test-Path env:WP14_CONST) {{ $env:WP14_CONST }} else {{ "__OCX_ABSENT__" }}; '
            'Write-Output ("@" + "@{label}@" + "@" + $v)'
        ),
    },
}


@pytest.mark.parametrize("shell", tuple(_CLOBBER_ARMS))
def test_ec_hook_017_a_clobbered_registration_is_repaired_by_re_sourcing(shell: str, arena: Arena) -> None:
    """EC-HOOK-017 — the "already registered" marker must not outlive the registration it guards.

    Three arms keep the two apart: bash and zsh guard on the
    `__ocx_prompt_hook` **function** while registering into `PROMPT_COMMAND` /
    `precmd_functions`, and pwsh guarded on the `$global:__ocxPrevPrompt`
    **variable** while registering as `function:prompt`. A prompt owner that
    assigns its slot wholesale drops the registration and leaves the marker, so
    the guard reads "already registered" for a shell that no longer reconciles —
    and re-sourcing the activation repairs nothing. A new terminal was the only
    recovery, and nothing said so.

    The third `cd` is what makes this row honest. Re-sourcing the activation
    emits a startup `__OCX_ENV_STATE` for whatever directory the shell is in, so
    a probe taken right after the re-source can read the repaired value without
    any hook having fired. Moving to a *third* project afterwards leaves the
    hook as the only thing that could apply it.

    Red before the fix, on `test/bin/ocx` built from the parent commit::

        uv run pytest tests/test_shell_reconcile.py -k ec_hook_017 -x

    reported `repaired == 'alpha'` for all three arms — the shell still carried
    the first project's value two `cd`s and one full re-source later.

    fish and elvish are absent from the matrix by construction, not by omission:
    each keeps its marker *inside* the registration (fish's `functions -q
    __ocx_prompt_hook` asks about the very function that carries `--on-event
    fish_prompt`; elvish reads the rest parameter of the registered closure), so
    neither has a marker that can outlive what it guards. Nushell reads its marker out
    of the registered closure's own source, and has its own row in
    `test_shell_reconcile_edge_cases.py`. ash, ksh, dash and batch host no
    per-prompt hook to clobber.
    """
    arm = _CLOBBER_ARMS[shell]
    shell_abs = _require(shell)
    alpha = _locked_project(arena, "alpha", 'WP14_CONST = "alpha"\n')
    beta = _locked_project(arena, "beta", 'WP14_CONST = "beta"\n')
    gamma = _locked_project(arena, "gamma", 'WP14_CONST = "gamma"\n')

    env = arena.env(shell_abs)
    env["TERM"] = arm["term"]
    env["PS1"] = ""
    activate = arm["activate"].format(ocx=arena.ocx)

    output = matrix.pty_session(
        [shell_abs, *arm["launch"].split()],
        [
            activate,
            arm["cd"].format(project=alpha),
            arm["probe"].format(label="pre"),
            arm["clobber"],
            arm["cd"].format(project=beta),
            arm["settle"],
            arm["probe"].format(label="clobbered"),
            activate,
            arm["cd"].format(project=gamma),
            arm["settle"],
            arm["probe"].format(label="repaired"),
        ],
        cwd=arena.projects,
        env=env,
    )
    found = matrix.probes(output)
    assert found.get("pre") == "alpha", (
        f"the fixture must reconcile before anything is clobbered\npty transcript:\n{output}"
    )
    assert found.get("clobbered") == "alpha", (
        "the clobber must actually stop the hook — a `beta` here means the registration survived "
        f"the assignment and this row proves nothing about repair\npty transcript:\n{output}"
    )
    assert found.get("repaired") == "gamma", (
        "re-sourcing the activation must re-register a clobbered hook: the guard has to ask about "
        f"the registration, not about a marker that outlives it\npty transcript:\n{output}"
    )


def test_a_windows_only_row_is_out_of_scope_for_this_matrix() -> None:
    """The zoo is Linux; the Windows leg (batch/WinPS) is WP-18's."""
    if os.name == "nt":
        pytest.fail("this module is skipped on Windows by pytestmark; reaching here means the guard broke")
    pytest.skip(
        "Windows-only rows (cmd/batch PATH idempotency, Windows PowerShell 5.1) need a Windows runner; "
        f"os.name is {os.name!r} — WP-18 owns the cross-platform legs"
    )


# ---------------------------------------------------------------------------
# The per-prompt change summary
# ---------------------------------------------------------------------------

# The one summary token per changed variable, as it rides the bash arm's
# `printf` to stderr. Anchored on the mark so the coexistence and
# not-activated lines — which also start `ocx: ` — can never satisfy it.
_SUMMARY = re.compile(r"printf '%s\\n' '(ocx: [-+~][^']*)' >&2")

# The summary line is inked by default (the prompt channel is terminal-bound
# unless NO_COLOR and friends say otherwise), so the SGR sequences sit between
# `ocx:` and the mark and break the anchor below.
_SGR = re.compile("\x1b\\[[0-9;]*m")


def _summary(result: subprocess.CompletedProcess[str]) -> str | None:
    """The change-summary line the emitted stream prints to stderr, if any.

    Styling is stripped before matching rather than suppressed with NO_COLOR:
    these rows assert the *marks*, and running them uncoloured would leave the
    shipped path — the coloured one — unexercised at this level. That colour is
    emitted at all, and is absent under NO_COLOR, is proven in the Rust suite.
    """
    match = _SUMMARY.search(_SGR.sub("", result.stdout))
    return match.group(1) if match else None


def _carrier_of(result: subprocess.CompletedProcess[str]) -> str:
    match = re.search(rf"export {matrix.CARRIER}='([^']+)'", result.stdout)
    assert match, f"the fixture must emit a carrier:\n{result.stdout}"
    return match.group(1)


def test_summary_marks_a_first_apply_as_added(arena: Arena) -> None:
    """A variable no previous ledger recorded is ``+VAR``, except at a shell's first prompt, which is silent."""
    project = _locked_project(arena, "alpha", 'WP15_CONST = "alpha"\nPATH = { type = "path", value = "binA" }\n')
    (project / "binA").mkdir()
    outside = arena.projects.parent / "outside"
    outside.mkdir()

    opened_inside = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    assert "export WP15_CONST='alpha'" in opened_inside.stdout, "the first prompt must still apply the project"
    assert _summary(opened_inside) is None, "a new shell prints no summary, inside a project either"

    carrier = _carrier_of(matrix.reconcile(arena.ocx, "bash", outside, arena.env()))
    entered = matrix.reconcile(arena.ocx, "bash", project, arena.env(), carrier=carrier)
    assert _summary(entered) == "ocx: +PATH +WP15_CONST"


def test_summary_folds_a_variable_that_is_both_set_and_pruned_into_one_token(arena: Arena) -> None:
    """The reported defect, end to end.

    A recompose that swaps one ``PATH`` element emits a prepend **and** a
    removal for the same variable, so a summary built per emitted statement
    printed two tokens for one variable (``+PATH ~PATH``) — and named it added
    when it had changed. One variable is one token, and the mark is the delta
    against the ledger.
    """
    project = _locked_project(arena, "alpha", 'WP15_CONST = "alpha"\nPATH = { type = "path", value = "binA" }\n')
    (project / "binA").mkdir()
    (project / "binB").mkdir()
    first = matrix.reconcile(arena.ocx, "bash", project, arena.env())
    carrier = _carrier_of(first)

    live = arena.env(PATH=f"{project / 'binA'}{os.pathsep}{matrix.BASE_PATH}", WP15_CONST="alpha")
    matrix.write_project(project, 'WP15_CONST = "beta"\nPATH = { type = "path", value = "binB" }\n')
    assert matrix.run_lock(arena.ocx, project, live).returncode == 0, "the fixture must relock"
    changed = matrix.reconcile(arena.ocx, "bash", project, live, carrier=carrier)

    assert str(project / "binB") in changed.stdout, "the fixture must actually swap the element, or folding proves nothing"
    assert str(project / "binA") in changed.stdout, "the fixture must also prune the old element, or folding proves nothing"
    assert _summary(changed) == "ocx: ~PATH ~WP15_CONST"


def test_summary_marks_a_variable_the_next_ledger_stops_recording_as_retired(arena: Arena) -> None:
    """Leaving the project retires both variables: ``-VAR``, never ``~VAR``."""
    project = _locked_project(arena, "alpha", 'WP15_CONST = "alpha"\nPATH = { type = "path", value = "binA" }\n')
    (project / "binA").mkdir()
    carrier = _carrier_of(matrix.reconcile(arena.ocx, "bash", project, arena.env()))

    outside = arena.projects.parent / "outside"
    outside.mkdir()
    live = arena.env(PATH=f"{project / 'binA'}{os.pathsep}{matrix.BASE_PATH}", WP15_CONST="alpha")
    left = matrix.reconcile(arena.ocx, "bash", outside, live, carrier=carrier)

    assert _summary(left) == "ocx: -PATH -WP15_CONST"


def test_summary_is_silent_when_the_prompt_changes_nothing(arena: Arena) -> None:
    """A settled prompt emits no statements and says nothing about them either."""
    project = _locked_project(arena, "alpha", 'WP15_CONST = "alpha"\nPATH = { type = "path", value = "binA" }\n')
    (project / "binA").mkdir()
    carrier = _carrier_of(matrix.reconcile(arena.ocx, "bash", project, arena.env()))

    live = arena.env(PATH=f"{project / 'binA'}{os.pathsep}{matrix.BASE_PATH}", WP15_CONST="alpha")
    settled = matrix.reconcile(arena.ocx, "bash", project, live, carrier=carrier)

    exports = [line for line in settled.stdout.splitlines() if line.startswith("export ") and matrix.CARRIER not in line]
    assert exports == [], f"the fixture must settle, or the silence proves nothing:\n{settled.stdout}"
    # Every `ocx:` line, not only a well-formed summary — an EMPTY summary
    # (`ocx: ` with no tokens) is exactly what a broken silence check emits, and
    # `_summary`'s mark anchor would not see it.
    # Styling is stripped first, exactly as `_summary` does: the line is inked,
    # so the `'` is followed by an SGR sequence and the literal `'ocx: ` never
    # occurs. Without this the filter is empty in every state — it would report
    # silence just as loudly for a prompt that narrated.
    spoken = [line for line in _SGR.sub("", settled.stdout).splitlines() if "'ocx: " in line]
    assert spoken == [], f"a prompt that changed nothing narrates nothing:\n{settled.stdout}"
