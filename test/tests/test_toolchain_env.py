# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `ocx env` (toolchain-tier composed-env command).

Encodes handshake_toolchain_cli.md §3 The `env` command contracts — updated to the
context-format model (format reversal, no longer "backend-first JSON default"):

- ``ocx env`` (no project) → exit 64 (UsageError)
- ``ocx env`` in a project → plain table by default (context-level format, same
  as every other command; NOT JSON, NOT sourceable)
- ``ocx --format json env`` → JSON (root flag, NOT a subcommand flag)
- ``ocx env --format plain`` → clap usage error (exit 64, flag no longer exists)
- ``ocx env --shell=bash`` → bash eval-safe export lines (``--shell`` unchanged)
- ``ocx env --shell=sh`` → POSIX export lines byte-identical to ``--shell=dash``
- Bare ``--shell`` (no value, undetectable SHELL) → exit 64
- ``--global`` ⟂ ``--project`` → clap exit 64 (UsageError)
- ``ocx package env <ids> --shell=zsh`` → sourceable zsh lines (reuses env.rs)
- ``--shell ripgrep`` is NOT swallowed (require_equals enforced)
- Legacy commands (``ocx install``, ``ocx shell env``) → exit 64 (clap)
"""
from __future__ import annotations

import json
import os
import re as _re_te
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from uuid import uuid4

import pytest

from src import shell_matrix as matrix
from src.helpers import bash_executable, make_package, write_ocx_toml
from src.registry import fetch_platform_manifest_digest
from src.runner import OcxRunner
from src.shell_eval import (
    PATH_HELPERS,
    git_bash_env,
    require_dirs_on_path,
    run_after_sourcing,
)
from src.toolchain_fixtures import (
    locked_project,
    resolved_toolchain_bin,
    resolved_toolchain_home,
    run_in,
)

pytestmark = pytest.mark.command("toolchain_env")

# ---------------------------------------------------------------------------
# Exit code constants — mirror crates/ocx_lib/src/cli/exit_code.rs
# ---------------------------------------------------------------------------

EXIT_SUCCESS = 0
EXIT_USAGE = 64  # UsageError (sysexits EX_USAGE)

# ---------------------------------------------------------------------------
# Helpers (DAMP — descriptive and meaningful, co-located with tests)
# ---------------------------------------------------------------------------


def _make_project(
    ocx: OcxRunner,
    tmp_path: Path,
    label: str,
    bin_name: str = "tool",
    *,
    no_bin_scan: bool = False,
    integrations: dict | None = None,
) -> tuple[Path, str]:
    """Publish a package, create a locked + pulled project, return (project_dir, fq).

    ``no_bin_scan``: pass ``--no-bin-scan`` to ``ocx package create`` so the
    default Auto-mode scan never fills a `binaries` claim from `bin_name`'s
    interface-visible executable — for fixtures that must stay genuinely
    claim-less.

    ``integrations``: sets the published package's metadata sidecar
    ``integrations`` map (``adr_package_integrations.md``).
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_{label}"
    make_package(
        ocx, repo, "1.0.0", tmp_path, cascade=False, bins=[bin_name],
        no_bin_scan=no_bin_scan, integrations=integrations,
    )
    fq = f"{ocx.registry}/{repo}:1.0.0"

    project = tmp_path / f"proj_{label}"
    project.mkdir()
    write_ocx_toml(project, f'[tools]\n{bin_name} = "{fq}"\n')

    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS
    return project, fq


# ---------------------------------------------------------------------------
# C2 — root `ocx env`: no-project exit 64
# ---------------------------------------------------------------------------


def test_env_no_project_exits_64(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env`` outside a project tree → exit 64 (UsageError).

    C2 contract: no ``ocx.toml`` in scope → the toolchain-tier command exits
    with the same ``UsageError`` (64) semantics as ``ocx exec`` / ``ocx pull``.
    """
    empty = tmp_path / "no_project"
    empty.mkdir()
    result = run_in(ocx, empty, "env", env_extra={"OCX_NO_PROJECT": "1"})
    assert result.returncode == EXIT_USAGE, (
        f"ocx env with no project must exit 64 (UsageError); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# C2 — default output is plain table (context-level format, NOT JSON)
# ---------------------------------------------------------------------------


@pytest.mark.smoke
def test_env_in_project_default_plain(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env`` in a project outputs a plain table by default (no flags).

    Context-format model: output format is the root ``--format`` concern (same
    as every other command).  The default is plain.  The subcommand ``--format``
    flag was deleted from ``ToolchainEnv`` — format is no longer env-specific.
    JSON requires the ROOT flag: ``ocx --format json env``.
    """
    project, _ = _make_project(ocx, tmp_path, "plain_default")
    result = run_in(ocx, project, "env")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx env must succeed in a project; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    # Default must be a plain table, NOT JSON.
    try:
        json.loads(result.stdout)
        pytest.fail(
            f"ocx env default output must NOT be JSON; got:\n{result.stdout!r}\n"
            f"(subcommand --format deleted; plain is the context default)"
        )
    except json.JSONDecodeError:
        pass  # expected: plain table is not valid JSON
    # Plain output must not contain export statements (not sourceable).
    assert "export " not in result.stdout, (
        f"plain table output must NOT contain 'export' lines; got:\n{result.stdout!r}"
    )
    # Must contain at least one non-empty line (actual table content).
    non_empty = [ln for ln in result.stdout.splitlines() if ln.strip()]
    assert non_empty, (
        f"plain output must contain at least one data row; got:\n{result.stdout!r}"
    )


# ---------------------------------------------------------------------------
# C2 — `--format` is a global flag: before or after the subcommand
# ---------------------------------------------------------------------------


def test_env_subcommand_format_flag_is_the_global_flag(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env --format json`` equals ``ocx --format json env``: ``--format`` is a global flag."""
    project, _ = _make_project(ocx, tmp_path, "global_format")
    after = run_in(ocx, project, "env", "--format", "json")
    before = run_in(ocx, project, "--format", "json", "env")
    assert after.returncode == before.returncode == EXIT_SUCCESS, (after.stderr, before.stderr)
    assert json.loads(after.stdout) == json.loads(before.stdout)


def test_env_root_format_json_emits_json(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx --format json env`` emits JSON (context-level root flag).

    JSON output requires the ROOT flag (before the subcommand).  This is the
    machine-readable form for backend tools.  The JSON shape must be parseable
    and contain an ``entries`` key.
    """
    project, _ = _make_project(ocx, tmp_path, "root_fmt_json")
    # Root --format flag must come BEFORE the subcommand name.
    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "env"],
        cwd=project,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --format json env must succeed in a project; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    try:
        data = json.loads(result.stdout)
    except json.JSONDecodeError as exc:
        pytest.fail(
            f"ocx --format json env output must be valid JSON; got:\n{result.stdout!r}\n"
            f"parse error: {exc}"
        )
    assert "items" in data, (
        f"JSON must have 'items' key; got keys: {list(data.keys())}"
    )
    assert isinstance(data["items"], list), "items must be a list"


# ---------------------------------------------------------------------------
# C2 — `--shell=bash` emits bash eval-safe export lines
# ---------------------------------------------------------------------------


def test_env_shell_bash_emits_export_lines(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env --shell=bash`` emits bash-sourceable export lines.

    C2 contract: ``--shell[=NAME]`` is the ONLY eval-safe channel.
    Output must contain ``export`` statements valid for bash ``-n`` check.
    """
    project, _ = _make_project(ocx, tmp_path, "shell_bash")
    result = run_in(ocx, project, "env", "--shell=bash")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx env --shell=bash must succeed; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    stdout = result.stdout
    assert "export" in stdout, (
        f"--shell=bash must emit export lines; got:\n{stdout!r}"
    )
    # Must be valid bash syntax.
    bash = bash_executable()
    if bash is None:
        pytest.skip("bash required")
    bash_check = subprocess.run(
        [bash, "-n", "-c", stdout],
        capture_output=True,
        text=True, check=False,
    )
    assert bash_check.returncode == 0, (
        f"--shell=bash output failed `bash -n` check: {bash_check.stderr}\n"
        f"output was:\n{stdout!r}"
    )


# ---------------------------------------------------------------------------
# C5 — `--shell=sh` ≡ `--shell=dash` (byte-identical POSIX output)
# ---------------------------------------------------------------------------


def test_env_shell_sh_identical_to_dash(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env --shell=sh`` is byte-identical to ``ocx env --shell=dash``.

    C5 contract: ``sh`` is a PossibleValue alias on ``Shell::Dash`` — no new
    enum variant, same code path, same bytes.  The POSIX login exporter runs
    ``ocx --global env --shell=sh`` and must get the same output as
    ``--shell=dash``.
    """
    project, _ = _make_project(ocx, tmp_path, "sh_eq_dash")
    sh_result = run_in(ocx, project, "env", "--shell=sh")
    dash_result = run_in(ocx, project, "env", "--shell=dash")

    assert sh_result.returncode == EXIT_SUCCESS, (
        f"--shell=sh must succeed; rc={sh_result.returncode}\n"
        f"stderr:\n{sh_result.stderr}"
    )
    assert dash_result.returncode == EXIT_SUCCESS, (
        f"--shell=dash must succeed; rc={dash_result.returncode}\n"
        f"stderr:\n{dash_result.stderr}"
    )
    assert sh_result.stdout == dash_result.stdout, (
        "C5: --shell=sh output must be byte-identical to --shell=dash;\n"
        f"  sh:   {sh_result.stdout!r}\n"
        f"  dash: {dash_result.stdout!r}"
    )
    # Sanity: both must have POSIX export form.
    assert "export" in sh_result.stdout, (
        f"--shell=sh must emit POSIX export lines; got:\n{sh_result.stdout!r}"
    )


# ---------------------------------------------------------------------------
# C2 — bare `--shell` (no value) with undetectable SHELL → exit 64
# ---------------------------------------------------------------------------


def test_env_bare_shell_undetectable_exits_64(ocx: OcxRunner, tmp_path: Path) -> None:
    """Bare ``--shell`` (no ``=NAME``) autodetects or exits 64.

    C2 contract: bare ``--shell`` triggers autodetect via ``$SHELL`` and/or
    parent process detection.  When detection succeeds (exit 0, export lines
    emitted), the test passes trivially.  When detection fails (``$SHELL``
    unset AND parent process undetectable), the binary must exit 64
    (UsageError), NOT exit 2 (clap parse error).

    Parent-process detection via ``/proc`` is available on Linux, so this
    test typically sees exit 0 on Linux CI.  The key regression guard is that
    exit 2 (clap swallowed a positional as shell name) never occurs.
    """
    project, _ = _make_project(ocx, tmp_path, "bare_shell")
    # Unset SHELL so autodetect falls back to parent-process detection.
    env = dict(ocx.env)
    env.pop("SHELL", None)
    result = subprocess.run(
        [str(ocx.binary), "env", "--shell"],
        cwd=project,
        capture_output=True,
        text=True,
        env=env, check=False,
    )
    # Acceptable outcomes:
    # - exit 0: detection succeeded (parent process or $SHELL), export lines emitted.
    # - exit 64: detection genuinely failed (no $SHELL, no parent signal).
    # NOT acceptable: exit 2 (clap error — means --shell swallowed a positional).
    assert result.returncode in (EXIT_SUCCESS, EXIT_USAGE), (
        f"bare --shell must exit 0 (detected) or 64 (undetectable); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# C2 — `--global` ⟂ `--project` → clap conflict exit 2
# ---------------------------------------------------------------------------


def test_env_global_and_project_conflict_exits_64(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx env --global --project ./p`` → clap conflict, exit 64 (UsageError).

    C2 contract: the ``--global`` ⟂ ``--project`` constraint is unchanged
    from a4211591 and continues to be enforced by clap's ``conflicts_with``.
    OCX maps all clap parse-level rejections to UsageError (exit 64, sysexits
    EX_USAGE) — not to clap's default exit 2. This matches the observed
    binary behaviour and the ``test_top_level_hook_env_removed`` precedent.
    """
    project = tmp_path / "proj_conflict"
    project.mkdir()
    result = run_in(
        ocx,
        tmp_path,
        "--global",
        "--project",
        str(project),
        "env",
    )
    assert result.returncode != 0, (
        f"--global + --project must conflict (non-zero exit); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert result.returncode == EXIT_USAGE, (
        f"--global + --project must exit {EXIT_USAGE} (UsageError); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    # Confirm clap's conflict message is present.
    assert "cannot be used with" in result.stderr or "conflicts" in result.stderr.lower(), (
        f"expected clap conflict message in stderr; got:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# C3 — `ocx package env <ids> --shell=zsh` (reuses env.rs, OCI-tier)
# ---------------------------------------------------------------------------


def test_package_env_shell_zsh_emits_sourceable(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx package env <id> --shell=zsh`` emits zsh-sourceable lines.

    C3 contract: ``ocx package env`` reuses ``env.rs::execute`` (auto-installs
    via ``find_or_install_all``).  With ``--shell=zsh`` the output is zsh
    eval-safe export lines.  W5: do NOT assert no-download — auto-install is
    deliberate (handshake §2).
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_pkgenv_zsh"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    fq = f"{ocx.registry}/{repo}:1.0.0"

    # Install first (package env needs it installed).
    assert run_in(ocx, tmp_path, "package", "install", fq).returncode == EXIT_SUCCESS

    result = run_in(ocx, tmp_path, "package", "env", "--shell=zsh", fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"package env --shell=zsh must succeed; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    # Zsh uses the same `export KEY="value"` form as bash/dash.
    assert "export" in result.stdout, (
        f"package env --shell=zsh must emit export lines; got:\n{result.stdout!r}"
    )


# ---------------------------------------------------------------------------
# C3/R4 — `--shell ripgrep` is NOT swallowed (require_equals enforced)
# ---------------------------------------------------------------------------


def test_package_env_shell_require_equals_not_swallowed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx package env --shell ripgrep`` must NOT swallow `ripgrep` as shell.

    R4 contract: ``require_equals=true`` on ``--shell`` means a following
    positional (the OCI identifier) cannot be mistaken for the shell name.
    The command must parse correctly even when ``--shell`` has no ``=value``.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_req_eq"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    fq = f"{ocx.registry}/{repo}:1.0.0"
    assert run_in(ocx, tmp_path, "package", "install", fq).returncode == EXIT_SUCCESS

    # `--shell ripgrep` (space, no `=`) → should be parsed as bare --shell
    # (autodetect) with `fq` as the positional identifier.  It must NOT
    # treat `fq` as the shell name and fail with an invalid-shell-value error.
    # The result is either success (if SHELL is detectable) or exit 64
    # (UsageError, undetectable SHELL) — but NOT exit 2 (clap swallowed).
    result = subprocess.run(
        [str(ocx.binary), "package", "env", "--shell", fq],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    # Must NOT be a clap value-validation error (which would be exit 2 or
    # 64-from-clap saying "invalid shell name").  The key assertion is that
    # `fq` was NOT consumed as a shell name.  The actual exit code depends on
    # SHELL detectability; we assert it is not a clap "invalid value for
    # '--shell'" error by checking stderr.
    assert "invalid value" not in result.stderr.lower() or "shell" not in result.stderr.lower(), (
        f"--shell without = must NOT consume the next positional as shell name; "
        f"stderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# Deleted commands → clap exit 2
# ---------------------------------------------------------------------------


def test_root_install_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx install`` (root) → clap unrecognised-subcommand, exit 64 (UsageError).

    OCX maps all clap parse-level rejections to UsageError (exit 64, sysexits
    EX_USAGE). The command is deleted — use ``ocx package install`` instead.
    """
    result = run_in(ocx, tmp_path, "install", "something:1.0")
    assert result.returncode != 0, (
        "ocx install (root) must fail (deleted)"
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx install (root) must exit {EXIT_USAGE} (UsageError); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "unrecognized" in result.stderr.lower() or "install" in result.stderr.lower(), (
        f"expected clap unrecognized-subcommand in stderr; got:\n{result.stderr}"
    )


def test_shell_env_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx shell env`` → clap unrecognised subcommand, exit 64 (UsageError).

    OCX maps all clap parse-level rejections to UsageError (exit 64). The
    command is deleted — use ``ocx package env --shell[=NAME]`` instead.
    """
    result = run_in(ocx, tmp_path, "shell", "env", "something:1.0")
    assert result.returncode != 0, (
        "ocx shell env must fail (deleted)"
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell env must exit {EXIT_USAGE} (UsageError); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "unrecognized" in result.stderr.lower() or "env" in result.stderr.lower(), (
        f"expected clap unrecognized-subcommand in stderr; got:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# Block A2 — exit-64 regression tests for additional removed root commands
#
# Per handshake_toolchain_cli.md: ocx maps all clap parse-level
# rejections to UsageError (exit 64, EX_USAGE) — NOT exit 2 (clap default).
# Verified empirically. These regressions guard against accidental re-addition.
# ---------------------------------------------------------------------------


def test_root_uninstall_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx uninstall`` (root) → exit 64 (UsageError).

    Deleted in the handshake taxonomy refactor; use ``ocx package uninstall``.
    """
    result = run_in(ocx, tmp_path, "uninstall", "something:1.0")
    assert result.returncode == EXIT_USAGE, (
        f"ocx uninstall (root) must exit {EXIT_USAGE} (UsageError/clap); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert result.stderr.strip(), "clap must write a usage error to stderr"


def test_root_select_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx select`` (root) → exit 64 (UsageError).

    Deleted; use ``ocx package select``.
    """
    result = run_in(ocx, tmp_path, "select", "something:1.0")
    assert result.returncode == EXIT_USAGE, (
        f"ocx select (root) must exit {EXIT_USAGE} (UsageError/clap); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert result.stderr.strip(), "clap must write a usage error to stderr"


def test_root_deselect_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx deselect`` (root) → exit 64 (UsageError).

    Deleted; use ``ocx package deselect``.
    """
    result = run_in(ocx, tmp_path, "deselect", "something")
    assert result.returncode == EXIT_USAGE, (
        f"ocx deselect (root) must exit {EXIT_USAGE} (UsageError/clap); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert result.stderr.strip(), "clap must write a usage error to stderr"


def test_root_exec_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx exec`` (root) → exit 64 (UsageError).

    Deleted; use ``ocx package exec``.
    """
    result = run_in(ocx, tmp_path, "exec", "something:1.0", "--", "ls")
    assert result.returncode == EXIT_USAGE, (
        f"ocx exec (root) must exit {EXIT_USAGE} (UsageError/clap); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert result.stderr.strip(), "clap must write a usage error to stderr"


def test_env_global_no_toml_is_empty_env(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx --global env`` with no ``$OCX_HOME/ocx.toml`` → exit 0 (empty env).

    A global toolchain is OPTIONAL — "not configured yet" is a valid empty
    state, not a usage error (EX_USAGE). Querying an unconfigured global tier
    returns the empty set on the report path AND the eval-safe path, with no
    asymmetry between them. (History: this previously exited 64; the report-path
    error was reconsidered — an unconfigured global tier is not a misuse of the
    command, only a real failure like a corrupt lock is.)
    """
    ocx_home = Path(ocx.env["OCX_HOME"])
    global_toml = ocx_home / "ocx.toml"
    assert not global_toml.exists(), "precondition: no global ocx.toml (fresh test dir)"

    empty = tmp_path / "no_project"
    empty.mkdir()
    result = run_in(
        ocx, empty, "--global", "env",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --global env with no global toolchain must exit {EXIT_SUCCESS} (empty env, "
        f"not a usage error); got {result.returncode}\nstderr:\n{result.stderr}"
    )


def test_env_global_flag_override_survives_empty_toolchain(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx --global env --env X=1`` emits ``X=1`` even with no global
    toolchain at all — the sibling of ``test_env_global_no_toml_is_empty_env``
    for the one case where "nothing configured" must NOT mean "nothing to say".

    The empty-toolchain short-circuit is what makes this worth pinning: the
    global path returns early when neither a package nor a declaration
    contributes, so ``--env`` has to be folded into that decision, not applied
    after it. An override typed on this invocation is not the global file's to
    lose — least of all when there is no global file.
    """
    ocx_home = Path(ocx.env["OCX_HOME"])
    assert not (ocx_home / "ocx.toml").exists(), (
        "precondition: no global ocx.toml (fresh test dir)"
    )

    empty = tmp_path / "no_project"
    empty.mkdir()
    result = run_in(
        ocx, empty, "--global", "--format", "json", "env", "--env", "X=1",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --global env --env must exit {EXIT_SUCCESS} with no global toolchain; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    entries = {e["key"]: e["value"] for e in json.loads(result.stdout)["items"]}
    assert entries.get("X") == "1", (
        f"--env must survive the empty-toolchain short-circuit on the global "
        f"tier; entries={entries}"
    )


def test_env_global_no_toolchain_shell_is_silent_noop(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx --global env --shell=NAME`` with no toolchain → exit 0, empty stdout.

    Regression for the released Windows activation bug: the eval-safe ``--shell``
    channel is the login exporter that runs on EVERY shell start (``env.sh`` /
    ``env.ps1``). With no global toolchain configured it must stay silent — emit
    nothing and exit 0 — so a fresh install does not print a scary ERROR line on
    POSIX or feed ``$null`` into ``Invoke-Expression`` on PowerShell. The report
    path (no ``--shell``) keeps exit 64; see ``test_env_global_no_toml_exits_64``.
    """
    ocx_home = Path(ocx.env["OCX_HOME"])
    assert not (ocx_home / "ocx.toml").exists(), "precondition: no global ocx.toml"

    empty = tmp_path / "no_project"
    empty.mkdir()
    for shell in ("sh", "bash", "pwsh", "powershell"):
        result = run_in(
            ocx, empty, "--global", "env", f"--shell={shell}",
            env_extra={"OCX_NO_PROJECT": "1"},
        )
        assert result.returncode == EXIT_SUCCESS, (
            f"ocx --global env --shell={shell} with no toolchain must exit 0 "
            f"(silent no-op); got {result.returncode}\nstderr:\n{result.stderr}"
        )
        assert result.stdout == "", (
            f"ocx --global env --shell={shell} with no toolchain must emit nothing "
            f"on stdout; got:\n{result.stdout!r}"
        )


def test_env_global_corrupt_lock_is_empty_env_both_paths(ocx: OcxRunner, tmp_path: Path) -> None:
    """A corrupt ``$OCX_HOME/ocx.lock`` degrades to an empty env on BOTH the
    eval-safe ``--shell`` path and the report path (Gap A — lenient global tier).

    The §4 login exporter ``eval "$(ocx --global env --shell=sh)"`` runs on EVERY
    shell start; a corrupt/stale global lock must NOT break the shell. The global
    tier is lenient and consistent: "no usable global toolchain" is an empty env
    (exit 0) regardless of ``--shell`` — there is no shell/no-shell asymmetry. A
    corrupt global lock instead surfaces via the lock-rewriting commands
    (``ocx --global lock``/``add``/``update``), not this read-only exporter.
    (Before Gap A, only the clean "no lock" case was silenced — a parse failure
    propagated via ``?`` and broke the eval line on every shell start.)
    """
    ocx_home = Path(ocx.env["OCX_HOME"])
    # The global lock sits next to $OCX_HOME/ocx.toml — i.e. $OCX_HOME/ocx.lock.
    (ocx_home / "ocx.lock").write_text("@@@ this is not valid toml @@@\n")

    empty = tmp_path / "no_project"
    empty.mkdir()

    # Eval-safe path: empty env, exit 0, empty stdout.
    shell_result = run_in(
        ocx, empty, "--global", "env", "--shell=sh",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert shell_result.returncode == EXIT_SUCCESS, (
        f"corrupt global lock on --shell path must degrade to exit 0; "
        f"got {shell_result.returncode}\nstderr:\n{shell_result.stderr}"
    )
    assert shell_result.stdout == "", (
        f"corrupt global lock on --shell path must emit nothing on stdout; "
        f"got:\n{shell_result.stdout!r}"
    )

    # Report path: same lenient outcome — exit 0 (not a usage/data error).
    report_result = run_in(
        ocx, empty, "--global", "env",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert report_result.returncode == EXIT_SUCCESS, (
        f"corrupt global lock on the report path must also degrade to exit 0 "
        f"(lenient global tier — no shell/no-shell asymmetry); "
        f"got {report_result.returncode}\nstdout:\n{report_result.stdout}\nstderr:\n{report_result.stderr}"
    )


def test_env_shell_bash_explicit_emits_export_lines(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx env --shell=bash`` (explicit, no SHELL env) emits export lines.

    Block A2: verifies the explicit ``--shell=bash`` path works independently of
    the ``$SHELL`` environment variable. This is the eval-safe channel documented
    in the handshake §3. A project with a locked toolchain is required.
    """
    project, _ = _make_project(ocx, tmp_path, "explicit_shell_bash")
    # Unset SHELL to verify explicit --shell=bash does not depend on it.
    env_no_shell = dict(ocx.env)
    env_no_shell.pop("SHELL", None)
    result = subprocess.run(
        [str(ocx.binary), "env", "--shell=bash"],
        cwd=project,
        capture_output=True,
        text=True,
        env=env_no_shell, check=False,
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx env --shell=bash (explicit) must succeed even without $SHELL; "
        f"rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "export" in result.stdout, (
        f"--shell=bash explicit must emit export lines; got:\n{result.stdout!r}"
    )


# ---------------------------------------------------------------------------
# §8 / C9 — No-entrypoint package end-to-end via Modifier::Path
# (handshake §8, plan C9)
# ---------------------------------------------------------------------------


def test_no_entrypoint_global_tool_reachable_via_path_modifier(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """End-to-end: a package with NO entrypoints field but a PATH modifier is
    reachable after eval-ing ``ocx --global env --shell=sh`` output.

    §8 DELIVERABLE (handshake §8 / plan C9): closes the
    ``make_package``-always-emits-entrypoints blind spot.  This test
    deliberately omits ``entrypoints`` from the metadata so the package has no
    launcher symlinks.  The sole mechanism for tool resolution is the
    ``Modifier::Path`` (``PATH ⊳ ${installPath}/bin``) entry in the metadata
    env block.  If the composer drops Path-type entries for packages without
    entrypoints, this test fails.

    Flow:
    1. Publish a package with bins but NO ``entrypoints`` metadata field.
    2. ``ocx --global add`` records it in the global tier and installs+selects
       (global-tier ``add`` auto-sets the ``current`` selection; the signed
       handshake §1 contract — no manual ``ocx package select`` needed).
    3. ``ocx --global env --shell=sh`` emits POSIX export lines that prepend the
       package's ``content/bin/`` directory to PATH.
    4. Eval those lines in a non-interactive subshell → the no-entrypoint binary
       is resolvable via PATH (no launcher symlink required).
    """
    bin_name = "notool"  # deliberately not "hello" to catch cross-test leakage

    # Step 1: Publish a package with bins but NO entrypoints.
    # make_package default env has PATH ⊳ ${installPath}/bin (Modifier::Path)
    # and no entrypoints field — exactly the no-entrypoint fixture.
    pkg = make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path,
        cascade=False,
        bins=[bin_name],
        # Explicit env: only PATH (Modifier::Path) — no _HOME constant, no extras.
        # visibility=public so the global env composer includes it.
        env=[
            {
                "key": "PATH",
                "type": "path",
                "required": True,
                "value": "${installPath}/bin",
                "visibility": "public",
            },
        ],
    )
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"

    # Step 2: ocx --global add records + installs the package into the global tier.
    add_result = run_in(ocx, tmp_path, "--global", "add", fq)
    assert add_result.returncode == EXIT_SUCCESS, (
        f"add --global must succeed for no-entrypoint package; "
        f"rc={add_result.returncode}\nstderr:\n{add_result.stderr}"
    )

    # `add --global` installs AND auto-sets the `current` selection in the
    # global tier (signed handshake §1: "global IS the project toolchain — the
    # only difference is the load site"; no manual `ocx package select`).
    # `resolve_global_current_env` reads exactly this `current` symlink.

    # Step 3: get activation output.
    env_result = run_in(ocx, tmp_path, "--global", "env", "--shell=sh")
    assert env_result.returncode == EXIT_SUCCESS, (
        f"env --global --shell=sh must succeed after add; "
        f"rc={env_result.returncode}\nstderr:\n{env_result.stderr}"
    )
    assert "export" in env_result.stdout, (
        f"env --global --shell=sh must emit at least one export line; "
        f"got:\n{env_result.stdout!r}"
    )
    # Confirm PATH is among the exported vars (Modifier::Path must be visible).
    assert "PATH" in env_result.stdout, (
        f"PATH must appear in global env export (Modifier::Path activated); "
        f"got:\n{env_result.stdout!r}"
    )

    # Step 4: source the export lines in a non-interactive bash subshell and
    # assert the no-entrypoint binary is resolvable on the resulting PATH.
    # Block A1 fix: use run_after_sourcing (temp-file + dot-operator) instead of
    # eval "..." to handle paths with spaces, $, ", !, and \ correctly.

    # Directory presence, not a bare-name run: the fixture tool is a `.bat` on Windows.
    report = run_in(ocx, tmp_path, "--format", "json", "--global", "env")
    assert report.returncode == EXIT_SUCCESS, f"--format json --global env must succeed:\n{report.stderr}"
    path_dirs = [item["value"] for item in json.loads(report.stdout)["items"] if item["key"] == "PATH"]
    assert path_dirs, f"the composed env must carry a PATH entry; got:\n{report.stdout}"
    bash = bash_executable()
    assert bash is not None, "bash is required (Git for Windows' bash on Windows)"
    run_tool = "" if sys.platform == "win32" else f"command -v {bin_name} && {bin_name}\n"
    shell_result = run_after_sourcing(
        env_result.stdout,
        PATH_HELPERS + require_dirs_on_path(path_dirs) + "\n" + run_tool + "true",
        cwd=tmp_path,
        env=git_bash_env(dict(ocx.env), bash),
        shell=bash,
    )
    assert shell_result.returncode == EXIT_SUCCESS, (
        f"no-entrypoint binary '{bin_name}' must be on PATH after eval of "
        f"'ocx --global env --shell=sh'; "
        f"rc={shell_result.returncode}\n"
        f"stdout:\n{shell_result.stdout}\nstderr:\n{shell_result.stderr}"
    )
    if sys.platform != "win32":
        assert pkg.marker in shell_result.stdout, (
            f"no-entrypoint binary '{bin_name}' must run and print its marker "
            f"(proving the correct content/bin/ was on PATH, not a stale version); "
            f"marker={pkg.marker!r}\nstdout:\n{shell_result.stdout!r}"
        )


# ---------------------------------------------------------------------------
# Security regression tests — per-arm escaper hardening
#
# These acceptance-level tests verify that env metadata values containing
# shell metacharacters arrive **byte-literally** after `ocx env --shell=<x>`
# sourcing.  Byte-literal is the contract, not "carries a backslash": an
# over-escape is a silent wrong value, and the reconciler's `C == L.applied`
# guard compares the sourced value against what `Env::apply_entries` stores.
#
# Coverage:
#   - Bash/zsh history expansion: `!!` and `!<word>` trigger in interactive
#     shells.  `export_constant` rides a POSIX **single-quoted** literal, where
#     no expansion — history included — can fire, and the value survives
#     byte-exact (CWE-78 defence without corruption).
#   - Nushell: all four nushell emits use a plain, non-interpolating
#     double-quoted literal, so `$` is inert there and rides verbatim.  The
#     test asserts the emitted line carries the raw bytes (running Nushell is
#     not required in the test environment).
# ---------------------------------------------------------------------------


def test_env_bash_history_expansion_chars_land_literally(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """Bash history-expansion metacharacters in env metadata values land literally.

    Security regression (CWE-78) **and** value-fidelity regression:
    - ``!!`` would expand to the previous command in an interactive bash/zsh shell.
    - ``!word`` would expand the most-recent command starting with ``word``.

    ``export_constant`` emits a POSIX single-quoted literal, where no expansion
    fires at all, so both survive the eval-safe channel
    (``ocx env --shell=bash`` -> source) as the exact authored bytes.  The
    earlier double-quoted form escaped ``!`` as ``\\!``, which is *literal*
    inside double quotes in every measured shell — the variable then held
    ``version\\!\\!check`` where the in-process apply holds ``version!!check``.
    """
    # Publish a package with a constant env entry whose value contains !! and !word.
    danger_value = "version!!check !uname style"
    var_name = f"T_{unique_repo.upper().replace('-', '_')}_SECURITY_A"
    pkg_env = [
        {
            "key": var_name,
            "type": "constant",
            "value": danger_value,
            "visibility": "public",
        },
    ]
    make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False, env=pkg_env)
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"

    project = tmp_path / "proj_sec_a"
    project.mkdir()
    write_ocx_toml(project, f'[tools]\ntool = "{fq}"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    env_result = run_in(ocx, project, "env", "--shell=bash")
    assert env_result.returncode == EXIT_SUCCESS, (
        f"ocx env --shell=bash must succeed; rc={env_result.returncode}\n"
        f"stderr:\n{env_result.stderr}"
    )
    assert var_name in env_result.stdout, (
        f"export line for {var_name} must be present; got:\n{env_result.stdout!r}"
    )

    lines_with_var = [ln for ln in env_result.stdout.splitlines() if var_name in ln]
    assert lines_with_var, f"No export line found for {var_name}"
    var_line = lines_with_var[0]

    # The value rides a single-quoted literal — no expansion can fire inside
    # one — and carries the authored bytes with no backslash added.
    assert var_line == f"export {var_name}='{danger_value}'", (
        f"constant must be emitted as a POSIX single-quoted literal carrying the "
        f"authored bytes; got: {var_line!r}"
    )
    assert "\\!" not in var_line, (
        f"the value must not be backslash-escaped — `\\!` is literal inside a shell "
        f"string and would corrupt the stored value; line: {var_line!r}"
    )

    # Source the export lines and confirm the variable holds the exact bytes.
    shell_result = run_after_sourcing(
        env_result.stdout,
        f'printf "%s" "${{{var_name}}}"',
        cwd=project,
        env=dict(ocx.env),
        shell="bash",
        shell_flags="--norc --noprofile",
    )
    assert shell_result.returncode == EXIT_SUCCESS, (
        f"sourcing ocx env --shell=bash output with ! in value must succeed; "
        f"rc={shell_result.returncode}\nstderr:\n{shell_result.stderr}"
    )
    assert shell_result.stdout == danger_value, (
        f"the sourced value must be byte-identical to the authored one "
        f"(this is the `C == L.applied` operand); got {shell_result.stdout!r}"
    )


def test_env_nushell_dollar_env_home_lands_verbatim_in_output(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """``$env.HOME`` in an env metadata value rides verbatim in Nushell output.

    All four Nushell emits use a **plain**, non-interpolating double-quoted
    literal (``"..."``, never ``$"..."``), where ``$``, ``(`` and ``)`` carry no
    meaning.  Escaping them was therefore not a hardening but a corruption
    risk — it is correct only if Nushell recognises ``\\$`` as an escape in the
    plain form, an escape table this repository cannot verify.  Emitting no
    backslash is correct under both readings.

    The assertion is on the bytes emitted by ``ocx env --shell=nushell``;
    running Nushell in the test environment is not required.
    """
    danger_value = "$env.HOME/.config/mytool"
    var_name = f"T_{unique_repo.upper().replace('-', '_')}_SECURITY_B"
    pkg_env = [
        {
            "key": var_name,
            "type": "constant",
            "value": danger_value,
            "visibility": "public",
        },
    ]
    make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False, env=pkg_env)
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"

    project = tmp_path / "proj_sec_b"
    project.mkdir()
    write_ocx_toml(project, f'[tools]\ntool = "{fq}"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    env_result = run_in(ocx, project, "env", "--shell=nushell")
    assert env_result.returncode == EXIT_SUCCESS, (
        f"ocx env --shell=nushell must succeed; rc={env_result.returncode}\n"
        f"stderr:\n{env_result.stderr}"
    )
    assert var_name in env_result.stdout, (
        f"export line for {var_name} must be present; got:\n{env_result.stdout!r}"
    )

    lines_with_var = [ln for ln in env_result.stdout.splitlines() if var_name in ln]
    assert lines_with_var, f"No assignment line found for {var_name}"
    assert lines_with_var[0] == f'$env.{var_name} = "{danger_value}"', (
        f"the plain double-quoted literal must carry the authored bytes; "
        f"got: {lines_with_var[0]!r}"
    )
    assert "\\$" not in env_result.stdout, (
        f"no backslash escape may be emitted into a plain Nushell string; "
        f"got:\n{env_result.stdout!r}"
    )


# ---------------------------------------------------------------------------
# Lock shape: ``ocx env`` (global path) resolves per-platform leaf digest
# ---------------------------------------------------------------------------

_LEAF_RE_TE = _re_te.compile(r'"[^"]+"\s*=\s*"sha256:([0-9a-f]{64})"')


def test_env_global_resolves_host_leaf_digest(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx --global env`` resolves the host-platform leaf digest from
    ``$OCX_HOME/ocx.lock``'s ``[tool.platforms]`` — not a legacy ``pinned``
    index digest.

    Scenario: ``ocx --global add`` writes the global lock and installs the
    package blobs. Assert:
    1. The global lock carries ``[tool.platforms]``, no ``pinned =`` line,
       at least one leaf digest recorded.
    2. ``ocx --global env --shell=sh`` exits 0 and emits ``export`` lines.

    This is a distinct concern from the ``corrupt-lock`` lenient-path tests
    that exercise the empty-env degradation path; this test verifies the
    *happy* path.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_te_v3leaf"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["genv"])
    fq = f"{ocx.registry}/{repo}:1.0.0"

    empty = tmp_path / "no_proj_te"
    empty.mkdir()

    # ``ocx --global add`` installs the tool and writes the global lock + toml.
    add = subprocess.run(
        [str(ocx.binary), "--global", "add", fq],
        cwd=empty,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert add.returncode == EXIT_SUCCESS, (
        f"add --global must succeed; rc={add.returncode}\nstderr:\n{add.stderr}"
    )

    ocx_home = Path(ocx.env["OCX_HOME"])
    global_lock = ocx_home / "ocx.lock"
    assert global_lock.is_file(), "$OCX_HOME/ocx.lock must exist after add --global"
    lock_text = global_lock.read_text()

    assert "[tool.platforms]" in lock_text, (
        "global lock must carry a [tool.platforms] table"
    )
    leaf_digests = _LEAF_RE_TE.findall(lock_text)
    assert leaf_digests, (
        "global lock must record at least one per-platform leaf digest"
    )
    assert "pinned =" not in lock_text, (
        "global lock must NOT carry a legacy `pinned` line"
    )

    # ``ocx --global env --shell=sh`` must resolve the host-leaf and emit export lines.
    env_result = subprocess.run(
        [str(ocx.binary), "--global", "env", "--shell=sh"],
        cwd=empty,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert env_result.returncode == EXIT_SUCCESS, (
        "ocx --global env --shell=sh must exit 0 (resolves host-leaf from "
        f"[tool.platforms]); rc={env_result.returncode}\nstderr:\n{env_result.stderr}"
    )
    assert "export" in env_result.stdout, (
        f"--global env --shell=sh must emit export lines; got:\n{env_result.stdout!r}"
    )


# ---------------------------------------------------------------------------
# #176 — `-g/--group` group-scoped env composition (mirror `run`/`pull`)
# ---------------------------------------------------------------------------


def _make_multigroup_project(
    ocx: OcxRunner,
    tmp_path: Path,
    label: str,
) -> tuple[Path, dict[str, str]]:
    """Publish a default/lint/ci tool trio, lock + pull, return (project, home_keys).

    Each group owns one distinct package whose default env exposes
    ``{REPO}_HOME`` (public). The returned ``home_keys`` maps group name →
    that env key so tests can assert membership in the composed env.
    """
    repos: dict[str, str] = {}
    for group in ("default", "lint", "ci"):
        short = uuid4().hex[:8]
        repo = f"t_{short}_{label}_{group}"
        make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["tool"])
        repos[group] = repo

    project = tmp_path / f"proj_{label}"
    project.mkdir()
    reg = ocx.registry
    write_ocx_toml(
        project,
        f'[tools]\n{repos["default"]} = "{reg}/{repos["default"]}:1.0.0"\n\n'
        f'[group.lint.tools]\n{repos["lint"]} = "{reg}/{repos["lint"]}:1.0.0"\n\n'
        f'[group.ci.tools]\n{repos["ci"]} = "{reg}/{repos["ci"]}:1.0.0"\n',
    )
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull", "-g", "all").returncode == EXIT_SUCCESS

    home_keys = {g: r.upper().replace("-", "_") + "_HOME" for g, r in repos.items()}
    return project, home_keys


def _env_json_keys(ocx: OcxRunner, project: Path, *group_args: str) -> list[str]:
    """Run ``ocx --format json env [group_args]`` and return the entry keys, in order."""
    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "env", *group_args],
        cwd=project,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --format json env {' '.join(group_args)} must succeed; "
        f"rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    data = json.loads(result.stdout)
    assert "items" in data and isinstance(data["items"], list), (
        f"JSON must carry an 'items' list; got:\n{result.stdout!r}"
    )
    for entry in data["items"]:
        # Every row here comes from a tool package, so each names its package;
        # project `[env]` / `--env` rows (none in these fixtures) omit the key.
        assert set(entry) == {"key", "value", "kind", "package"}, (
            f"each package row must be {{key,value,kind,package}}; got: {entry!r}"
        )
        assert isinstance(entry["package"], str) and entry["package"], (
            f"package must name the contributing package; got: {entry!r}"
        )
    # Every row names the identifier `ocx.lock` pins for the package that contributes
    # it: the declared `registry/repository:tag`, then `@` and the platform digest.
    lock = tomllib.loads((project / "ocx.lock").read_text(encoding="utf-8"))
    pinned: dict[str, str] = {}
    for tool in lock["tool"]:
        assert len(tool["platforms"]) == 1, f"each fixture publishes one platform; got: {tool!r}"
        (digest,) = tool["platforms"].values()
        # The fixtures' repositories hold no `/`.
        pinned[tool["repository"].split("/", 1)[1]] = f"{tool['declared']}@{digest}"
    items = data["items"]
    for index, entry in enumerate(items):
        # Each fixture package contributes PATH, then `{REPO}_HOME`, whose key spells the repository.
        home = items[index + 1] if entry["key"] == "PATH" and index + 1 < len(items) else entry
        assert home["key"].endswith("_HOME"), f"row {entry!r} belongs to no fixture package; rows: {items!r}"
        repo = home["key"].removesuffix("_HOME").lower()
        assert entry["package"] == pinned.get(repo), (
            f"row {entry['key']!r} must name {pinned.get(repo)!r}, the lock pin of {repo!r}; got: {entry!r}"
        )
    return [entry["key"] for entry in data["items"]]


def _global_env_json_keys(ocx: OcxRunner, cwd: Path, *group_args: str) -> list[str]:
    """Run ``ocx --global --format json env [group_args]`` and return entry keys, in order.

    ``--global`` mirrors ``_env_json_keys`` but must precede the subcommand
    (root flag), so it cannot reuse that helper's fixed argv shape.
    """
    result = subprocess.run(
        [str(ocx.binary), "--global", "--format", "json", "env", *group_args],
        cwd=cwd,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --global --format json env {' '.join(group_args)} must succeed; "
        f"rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    data = json.loads(result.stdout)
    assert "items" in data and isinstance(data["items"], list), (
        f"JSON must carry an 'items' list; got:\n{result.stdout!r}"
    )
    return [entry["key"] for entry in data["items"]]


def test_env_single_group_scopes_to_that_group(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env -g lint`` composes lint only — the default group is NOT auto-included.

    #176 option-B contract (identical to ``ocx exec -g lint``): a single named
    group means only that group. The default group is opt-in via ``-g default``.
    """
    project, home = _make_multigroup_project(ocx, tmp_path, "single")
    keys = _env_json_keys(ocx, project, "-g", "lint")

    assert home["lint"] in keys, f"lint group's env var must be present; keys={keys}"
    assert home["default"] not in keys, (
        f"default group must NOT be auto-included with -g lint; keys={keys}"
    )
    assert home["ci"] not in keys, f"unrelated ci group must be absent; keys={keys}"


def test_env_default_plus_named_group_composes_both(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env -g default -g lint`` composes the default group AND lint.

    #176: the issue's "default + requested" case is served by naming both.
    """
    project, home = _make_multigroup_project(ocx, tmp_path, "twoflag")
    keys = _env_json_keys(ocx, project, "-g", "default", "-g", "lint")

    assert home["default"] in keys, f"default group must be present; keys={keys}"
    assert home["lint"] in keys, f"lint group must be present; keys={keys}"
    assert home["ci"] not in keys, f"unrequested ci group must be absent; keys={keys}"
    # Exact-order pin (#176): groups compose in the order requested on the
    # command line (`compose_tool_set` preserves user-specified group order),
    # and within each single-tool group the fixture's own metadata order is
    # PATH then `{REPO}_HOME` (`make_package`'s default env list, no
    # entrypoints synth-PATH since these fixtures declare none).
    assert keys == ["PATH", home["default"], "PATH", home["lint"]], (
        f"default+lint composition order must be [PATH, default HOME, PATH, "
        f"lint HOME]; got {keys}"
    )


# ---------------------------------------------------------------------------
# Package `integrations` (adr_package_integrations.md) — toolchain-tier
# scenarios S-003, S-005, and the cross-tier parity scenario S-002b. The
# rest of the acceptance coverage (S-001, S-002, S-004, S-006 through S-009,
# S-011, S-012, S-014) lives in test_env.py; the patch-companion scenario
# (S-013) lives in test_patches.py.
# ---------------------------------------------------------------------------


def test_env_json_integrations_ordered_across_roots(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """S-003: a project whose lock pins three tools, two of which declare
    integrations, composes the same shared `EnvVars` shape as the OCI tier
    (C-014). `[tools]` is a `BTreeMap<String, Identifier>`
    (`project/config.rs:33`), so composition visits bindings in
    lexicographic BINDING-NAME order, NOT file-declaration order and NOT
    the integration's own namespace order — the `ocx.toml` lines below
    declare ``c_tool`` before ``a_tool`` before ``b_tool``, so a
    declaration-order implementation would emit ``c_tool`` first and fail
    the assertion below. The two declaring bindings are deliberately given
    namespaces whose alphabetical order is the REVERSE of their
    binding-name order (``a_tool`` -> ``com.example.zz-a-tool``, ``c_tool``
    -> ``com.example.aa-c-tool``), so a namespace-sorting implementation
    would emit ``aa-c-tool`` before ``zz-a-tool`` and also fail. The
    non-declaring ``b_tool`` proves its absence does not shift the order
    of the two that do.
    """
    bindings: list[tuple[str, str | None]] = [
        ("c_tool", "com.example.aa-c-tool"),  # binding-name order: last; namespace order: first
        ("a_tool", "com.example.zz-a-tool"),  # binding-name order: first; namespace order: last
        ("b_tool", None),  # no integrations
    ]
    lines = ["[tools]"]
    for binding, namespace in bindings:
        short = uuid4().hex[:8]
        repo = f"t_{short}_te_s3_{binding}"
        kwargs = {"integrations": {namespace: {"k": binding}}} if namespace else {}
        make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["tool"], **kwargs)
        lines.append(f'{binding} = "{ocx.registry}/{repo}:1.0.0"')

    project = tmp_path / "proj_s3_order"
    project.mkdir()
    write_ocx_toml(project, "\n".join(lines) + "\n")
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "env"],
        cwd=project,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert result.returncode == EXIT_SUCCESS, result.stderr
    data = json.loads(result.stdout)

    namespaces_in_order = [row["integration_key"] for row in data["integrations"]]
    assert namespaces_in_order == ["com.example.zz-a-tool", "com.example.aa-c-tool"], (
        f"integrations must appear in binding-name order (a_tool before "
        f"c_tool), NOT namespace-sort order (which would put aa-c-tool "
        f"first) and NOT declaration order (which would put c_tool first); "
        f"the non-declaring middle tool contributes no row; "
        f"got {namespaces_in_order}"
    )


def test_env_shell_and_ci_exclude_integrations(ocx: OcxRunner, tmp_path: Path) -> None:
    """S-005 / C-018 (toolchain tier): neither `ocx env --shell` nor
    `ocx env --ci` carries integration data — both sinks return before
    `EnvVars` is even constructed, mirroring the OCI-tier contract."""
    marker = "TE_SHOULD_NOT_LEAK_a1b2"
    project, _ = _make_project(
        ocx, tmp_path, "integrations_shell_ci",
        integrations={"com.example.te-probe": {"marker": marker}},
    )

    # Positive control: the fixture genuinely declares an integration, so
    # the structured (JSON) path must see it — without this, the negative
    # assertions below pass just as well against a fixture that declares
    # nothing at all.
    json_result = run_in(ocx, project, "--format", "json", "env")
    assert json_result.returncode == EXIT_SUCCESS, json_result.stderr
    json_namespaces = [row["integration_key"] for row in json.loads(json_result.stdout)["integrations"]]
    assert "com.example.te-probe" in json_namespaces, (
        f"sanity: the fixture must actually declare the namespace; got {json_namespaces}"
    )

    shell_result = run_in(ocx, project, "env", "--shell=bash")
    assert shell_result.returncode == EXIT_SUCCESS, shell_result.stderr
    # Positive control: the shell channel must actually emit the guaranteed
    # PATH export (the fixture's tool binding) — otherwise "no leak" passes
    # vacuously against a channel that emitted nothing at all.
    assert "export PATH=" in shell_result.stdout, shell_result.stdout
    assert marker not in shell_result.stdout, shell_result.stdout
    assert "com.example.te-probe" not in shell_result.stdout, shell_result.stdout

    ci_result = run_in(ocx, project, "env", "--ci=gitlab")
    assert ci_result.returncode == EXIT_SUCCESS, ci_result.stderr
    # Positive control: the GitLab JSON-lines sink must carry the
    # guaranteed PATH entry — otherwise "no leak" passes vacuously against
    # an empty export.
    ci_names = {
        json.loads(line)["name"] for line in ci_result.stdout.splitlines() if line.strip()
    }
    assert "PATH" in ci_names, f"sanity: PATH must be present in the CI export; got {ci_names}"
    assert marker not in ci_result.stdout, ci_result.stdout
    assert "com.example.te-probe" not in ci_result.stdout, ci_result.stdout


def test_integrations_tier_parity_between_env_and_package_env(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """S-002b: the identical namespace filter works, unchanged, against both
    `ocx --format json env` (project tier) and
    `ocx --format json package env <id>` (OCI tier) — one shared `EnvVars`
    type (C-014), no case distinction, no shape difference (#221)."""
    project, fq = _make_project(
        ocx, tmp_path, "tier_parity",
        integrations={"com.microsoft.vscode": {"extensions": ["rust-lang.rust-analyzer"]}},
    )

    def _filtered(args: list[str], cwd: Path) -> list[object]:
        result = subprocess.run(
            [str(ocx.binary), "--format", "json", *args],
            cwd=cwd,
            capture_output=True,
            text=True,
            env=dict(ocx.env), check=False,
        )
        assert result.returncode == EXIT_SUCCESS, (
            f"ocx --format json {' '.join(args)} must succeed; "
            f"rc={result.returncode}\nstderr:\n{result.stderr}"
        )
        return [
            row["payload"]
            for row in json.loads(result.stdout)["integrations"]
            if row["integration_key"] == "com.microsoft.vscode"
        ]

    project_filtered = _filtered(["env"], project)
    package_filtered = _filtered(["package", "env", fq], project)

    assert project_filtered, "the project tier must carry at least one matching row"
    assert project_filtered == package_filtered, (
        f"the identical namespace filter must agree on both tiers; "
        f"project={project_filtered!r} package={package_filtered!r}"
    )


def test_env_all_keyword_composes_every_group(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env -g all`` composes default + every declared ``[group.*]``."""
    project, home = _make_multigroup_project(ocx, tmp_path, "allkw")
    keys = _env_json_keys(ocx, project, "-g", "all")

    for group, key in home.items():
        assert key in keys, f"-g all must include {group} group's {key!r}; keys={keys}"
    # Exact-order pin (#176): `expand_all_keyword` expands `all` to `default`
    # followed by every named `[group.*]` in alphabetical order (`ci` before
    # `lint`), and `compose_tool_set` preserves that group order. Within each
    # single-tool group, the fixture contributes PATH then `{REPO}_HOME`.
    assert keys == [
        "PATH",
        home["default"],
        "PATH",
        home["ci"],
        "PATH",
        home["lint"],
    ], (
        f"-g all composition order must be default, then alphabetical named "
        f"groups (ci, lint); got {keys}"
    )


def test_env_no_group_is_default_only(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env`` (no ``-g``) composes the default ``[tools]`` group only."""
    project, home = _make_multigroup_project(ocx, tmp_path, "noflag")
    keys = _env_json_keys(ocx, project)

    assert home["default"] in keys, f"default group must be present; keys={keys}"
    assert home["lint"] not in keys, f"lint group must be absent without -g; keys={keys}"
    assert home["ci"] not in keys, f"ci group must be absent without -g; keys={keys}"


def test_env_unknown_group_exits_64(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env -g nope`` on a project → exit 64 (unknown group, project tier)."""
    project, _ = _make_multigroup_project(ocx, tmp_path, "unknowng")
    result = run_in(ocx, project, "env", "-g", "nope")
    assert result.returncode == EXIT_USAGE, (
        f"unknown --group must exit 64 (project tier); got {result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    assert "nope" in result.stderr, f"stderr must name the unknown group; got:\n{result.stderr}"


@pytest.mark.parametrize(
    "group_value",
    ["lint,,ci", ",lint", "lint,", ",,"],
    ids=["middle", "leading", "trailing", "degenerate"],
)
def test_env_empty_group_segment_exits_64(ocx: OcxRunner, tmp_path: Path, group_value: str) -> None:
    """``ocx env -g <value>`` with any empty comma segment → exit 64 before any config load.

    Hardens beyond the single middle-segment case (``lint,,ci``): a leading
    comma (``,lint``), a trailing comma (``lint,``), and a comma-only value
    (``,,``) all parse to at least one empty string via clap's
    ``value_delimiter``, and each must be rejected identically.
    """
    project, _ = _make_multigroup_project(ocx, tmp_path, "emptyseg")
    result = run_in(ocx, project, "env", "-g", group_value)
    assert result.returncode == EXIT_USAGE, (
        f"empty --group comma segment ({group_value!r}) must exit 64; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# #176 global-tier gap — unknown `-g` group on the LENIENT global toolchain
# must degrade to an empty env (exit 0), not the project tier's exit 64.
# ---------------------------------------------------------------------------


def test_env_global_unknown_group_is_empty_env(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx --global env -g nonexistent-group`` → exit 0, empty env on both paths.

    Mirrors ``test_env_global_no_toolchain_shell_is_silent_noop``: the global
    tier is lenient (``selected_groups_global`` passes an unrecognised name
    through verbatim; a lock entry whose group never matches it is simply
    skipped — no ``UnknownGroup`` error the project tier would raise).

    Two observable channels are asserted:

    - ``--shell=sh`` (the eval-safe login-exporter channel): stdout must be
      exactly empty (the released-bug regression contract — see the
      no-toolchain sibling test).
    - ``--format json`` (the report path): stdout must decode to
      ``{"items": []}`` — the composed env is empty. The context-format
      *plain* report path is deliberately NOT asserted byte-empty here: the
      ``Printable`` single-table convention prints its column header row
      unconditionally, even with zero data rows (see
      ``api/data/env.rs::EnvVars::print_plain`` and the sibling
      ``test_env_global_no_toml_is_empty_env``, which likewise only checks
      the exit code on that path). "Empty env" means zero composed entries,
      not zero stdout bytes, on the plain-table report path.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_gunknown"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["tool"])
    fq = f"{ocx.registry}/{repo}:1.0.0"

    empty = tmp_path / "no_project"
    empty.mkdir()

    add_result = run_in(ocx, empty, "--global", "add", fq)
    assert add_result.returncode == EXIT_SUCCESS, (
        f"add --global must succeed to build the global toolchain fixture; "
        f"rc={add_result.returncode}\nstderr:\n{add_result.stderr}"
    )

    shell_result = run_in(ocx, empty, "--global", "env", "-g", "nonexistent-group", "--shell=sh")
    assert shell_result.returncode == EXIT_SUCCESS, (
        f"ocx --global env -g nonexistent-group --shell=sh must exit 0 (lenient "
        f"global tier); got {shell_result.returncode}\nstderr:\n{shell_result.stderr}"
    )
    assert shell_result.stdout == "", (
        f"unknown --group on the global --shell path must emit nothing on "
        f"stdout; got:\n{shell_result.stdout!r}"
    )

    report_result = run_in(
        ocx, empty, "--format", "json", "--global", "env", "-g", "nonexistent-group"
    )
    assert report_result.returncode == EXIT_SUCCESS, (
        f"ocx --global env -g nonexistent-group (report path) must exit 0; "
        f"got {report_result.returncode}\nstderr:\n{report_result.stderr}"
    )
    data = json.loads(report_result.stdout)
    assert data.get("items") == [], (
        f"unknown --group on the global report path must compose an empty "
        f"env; got:\n{report_result.stdout!r}"
    )


def test_env_global_group_scoped_composition(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx --global env -g <group>`` scopes composition on a multi-group
    GLOBAL lock, mirroring the project-tier ``-g`` membership contract.

    #176: the group-scoped composition guarantee extends to the global
    toolchain tier via ``selected_groups_global`` (default/all/named
    passthrough), not just the project tier's ``compose_tool_set``. Each
    group is built with a separate ``ocx --global add [--group <name>]``
    call (global ``add`` accepts one group per invocation).
    """
    repos: dict[str, str] = {}
    for group in ("default", "lint", "ci"):
        short = uuid4().hex[:8]
        repo = f"t_{short}_gscoped_{group}"
        make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["tool"])
        repos[group] = repo
    home = {g: r.upper().replace("-", "_") + "_HOME" for g, r in repos.items()}

    empty = tmp_path / "no_project"
    empty.mkdir()

    add_default = run_in(ocx, empty, "--global", "add", f"{ocx.registry}/{repos['default']}:1.0.0")
    assert add_default.returncode == EXIT_SUCCESS, add_default.stderr
    add_lint = run_in(
        ocx, empty, "--global", "add", "--group", "lint", f"{ocx.registry}/{repos['lint']}:1.0.0"
    )
    assert add_lint.returncode == EXIT_SUCCESS, add_lint.stderr
    add_ci = run_in(
        ocx, empty, "--global", "add", "--group", "ci", f"{ocx.registry}/{repos['ci']}:1.0.0"
    )
    assert add_ci.returncode == EXIT_SUCCESS, add_ci.stderr

    lint_keys = _global_env_json_keys(ocx, empty, "-g", "lint")
    assert home["lint"] in lint_keys, f"lint group must be present; keys={lint_keys}"
    assert home["default"] not in lint_keys, (
        f"default group must NOT be auto-included with -g lint; keys={lint_keys}"
    )
    assert home["ci"] not in lint_keys, f"unrelated ci group must be absent; keys={lint_keys}"

    all_keys = _global_env_json_keys(ocx, empty, "-g", "all")
    for group, key in home.items():
        assert key in all_keys, f"-g all must include {group} group's {key!r}; keys={all_keys}"

    both_keys = _global_env_json_keys(ocx, empty, "-g", "default", "-g", "lint")
    assert home["default"] in both_keys, f"default group must be present; keys={both_keys}"
    assert home["lint"] in both_keys, f"lint group must be present; keys={both_keys}"
    assert home["ci"] not in both_keys, f"unrequested ci group must be absent; keys={both_keys}"


# ---------------------------------------------------------------------------
# --pull / --no-pull — eager default (install on miss), opt-out stays offline
# ---------------------------------------------------------------------------


def _make_unpulled_project(
    ocx: OcxRunner,
    tmp_path: Path,
    label: str,
    bin_name: str = "tool",
) -> tuple[Path, str]:
    """Publish a package, create a locked but NOT pulled project."""
    short = uuid4().hex[:8]
    repo = f"t_{short}_{label}"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=[bin_name])
    fq = f"{ocx.registry}/{repo}:1.0.0"

    project = tmp_path / f"proj_{label}"
    project.mkdir()
    write_ocx_toml(project, f'[tools]\n{bin_name} = "{fq}"\n')

    assert run_in(ocx, project, "lock", "--no-pull").returncode == EXIT_SUCCESS
    return project, fq


def test_env_default_installs_missing(ocx: OcxRunner, tmp_path: Path) -> None:
    """Default ``ocx env`` materialises a locked-but-unpulled tool before
    composing (the historical auto-install behaviour): the tool's env is
    emitted and no missing-tool warning is printed; exit stays 0."""
    project, _fq = _make_unpulled_project(ocx, tmp_path, "eager")

    result = run_in(ocx, project, "env")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "PATH" in result.stdout, (
        f"default env must install the missing tool and emit its env\nstdout:\n{result.stdout}"
    )
    assert "not installed" not in result.stderr, result.stderr


def test_env_no_pull_warns_omits_and_leaves_store_untouched(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx env --no-pull`` stays strictly local: a locked-but-unmaterialised
    tool is warned about (with an ``ocx pull`` hint), omitted from the env, and
    NOT installed — a second ``--no-pull`` run still reports it missing, proving
    the exporter never contacted the registry or mutated the store."""
    project, _fq = _make_unpulled_project(ocx, tmp_path, "nopull")

    result = run_in(ocx, project, "env", "--no-pull")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "not installed" in result.stderr, (
        f"missing-tool warning expected on stderr\nstderr:\n{result.stderr}"
    )
    assert "ocx pull" in result.stderr, (
        f"warning must hint at `ocx pull`\nstderr:\n{result.stderr}"
    )
    assert "PATH" not in result.stdout, (
        f"unmaterialised tool must be omitted from the env\nstdout:\n{result.stdout}"
    )

    # The exporter must not have installed anything: a second --no-pull run
    # still misses (proves no network fetch, no store mutation).
    again = run_in(ocx, project, "env", "--no-pull")
    assert again.returncode == EXIT_SUCCESS, again.stderr
    assert "not installed" in again.stderr, (
        f"--no-pull must never materialise the tool\nstderr:\n{again.stderr}"
    )


def test_env_pull_flags_last_wins(ocx: OcxRunner, tmp_path: Path) -> None:
    """POSIX last-wins: ``--pull --no-pull`` stays local (warns + omits);
    ``--no-pull --pull`` materialises."""
    project, _fq = _make_unpulled_project(ocx, tmp_path, "lastwins")

    local = run_in(ocx, project, "env", "--pull", "--no-pull")
    assert local.returncode == EXIT_SUCCESS, local.stderr
    assert "not installed" in local.stderr, (
        f"--pull --no-pull must stay local\nstderr:\n{local.stderr}"
    )

    eager = run_in(ocx, project, "env", "--no-pull", "--pull")
    assert eager.returncode == EXIT_SUCCESS, eager.stderr
    assert "PATH" in eager.stdout, (
        f"--no-pull --pull must materialise\nstdout:\n{eager.stdout}"
    )


# ---------------------------------------------------------------------------
# adr_declared_binaries_metadata.md §4 — `binaries`/`entrypoints` JSON arrays
# ---------------------------------------------------------------------------


def _make_project_with_binaries(
    ocx: OcxRunner,
    tmp_path: Path,
    label: str,
    *,
    binaries: list[str],
    bin_name: str = "tool",
    dependencies: list[dict] | None = None,
):
    """Like `_make_project` but declares a `binaries` claim (and optionally
    dependencies) on the tool package before locking + pulling the project."""
    short = uuid4().hex[:8]
    repo = f"t_{short}_{label}"
    pkg = make_package(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        cascade=False,
        bins=[bin_name],
        binaries=binaries,
        dependencies=dependencies,
    )

    project = tmp_path / f"proj_{label}"
    project.mkdir()
    # Keyed on `repo`, never on `bin_name`: C-065 makes the lock entry name a
    # path component of every emitted path, so a table keyed on the declared
    # binary name puts that name in the output and any "the claim did not leak"
    # assertion below matches the path instead of a claim.
    write_ocx_toml(project, f'[tools]\n{repo} = "{pkg.fq}"\n')

    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS
    return project, pkg


def test_env_json_binaries_attribution_for_transitive_interface_dep(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx --format json env``'s ``binaries``/``entrypoints`` arrays include
    a transitively admitted interface dependency's claims, attributed to the
    dependency — not just the project's own root tool (ADR §4 Decision A:
    admitted-set closure via ``compose()``, not roots-only)."""
    dep = make_package(
        ocx,
        f"tenvbin_dep_{uuid4().hex[:8]}",
        "1.0.0",
        tmp_path,
        bins=["depbin"],
        binaries=["depbin"],
        cascade=False,
    )
    dep_digest = fetch_platform_manifest_digest(ocx.registry, dep.repo, dep.tag)
    project, root = _make_project_with_binaries(
        ocx,
        tmp_path,
        "rootcl",
        binaries=["roottool"],
        bin_name="roottool",
        dependencies=[{"identifier": dep.fq, "visibility": "interface"}],
    )

    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "env"],
        cwd=project,
        capture_output=True,
        text=True,
        env=dict(ocx.env), check=False,
    )
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --format json env must succeed; rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    data = json.loads(result.stdout)

    names = {b["name"]: b["package"] for b in data["binaries"]}
    # The root resolves from the project lock into a tagless pinned form
    # (`repo@sha256:...`), unlike the dep's tag-bearing `repo:tag@sha256:...`
    # — both are canonical identifiers, so assert repo prefix + digest
    # presence rather than the exact tag shape.
    root_name = names.get("roottool", "")
    assert root_name.startswith(f"{ocx.registry}/{root.repo}"), (
        f"root's own claim must attribute to the root package; got: {names}"
    )
    assert "@sha256:" in root_name, (
        f"root's own claim must carry a resolved digest; got: {names}"
    )
    assert names.get("depbin", "").endswith(f"@{dep_digest}"), (
        f"transitive interface dep's claim must attribute to the dep, not the root; got: {names}"
    )
    assert data["entrypoints"] == [], data["entrypoints"]


def test_env_shell_output_excludes_binaries_when_the_binding_equals_the_claim(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``--shell`` carries no ``binaries`` claim even when the lock entry and the
    declared binary share one name — the common real configuration.

    ``_make_project_with_binaries`` keys ``[tools]`` on ``repo`` so the two
    substring assertions in the sibling tests can discriminate at all: C-065
    makes a lock entry's name a path component of every emitted value, so a
    fixture that spells them identically matches its own path. This case keeps
    that configuration covered by asserting on the claim's **shape** instead —
    the JSON ``binaries`` array is where a leak would be visible, and it must be
    absent from the eval-safe channel while present in the report.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_bindingclaim"
    pkg = make_package(
        ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["roottool"], binaries=["roottool"]
    )
    project = tmp_path / "proj_bindingclaim"
    project.mkdir()
    # Binding == claim, deliberately: `[tools] roottool = ...` over a package
    # claiming `roottool`.
    write_ocx_toml(project, f'[tools]\nroottool = "{pkg.fq}"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    shell = run_in(ocx, project, "env", "--shell=bash")
    assert shell.returncode == EXIT_SUCCESS, shell.stderr
    assert "export" in shell.stdout, shell.stdout
    # Shape, not substring. Not "no braces or brackets": the bash PATH-prepend
    # idiom is built from `${PATH-}`, `${PATH//…}` and `[ "$PATH" != … ]`, so
    # both characters are ordinary shell syntax here. The discriminating shape is
    # the attribution array's own JSON key spellings, which no export line has.
    assert "binaries" not in shell.stdout.lower(), shell.stdout
    for key in ('"name"', '"package"', '"entrypoints"'):
        assert key not in shell.stdout, (
            f"the eval-safe channel carries no claim-attribution JSON key {key}: {shell.stdout!r}"
        )

    # The positive half: the claim exists and the report does carry it, so the
    # negative above is not passing for want of a claim to leak.
    report = subprocess.run(
        [str(ocx.binary), "--format", "json", "env"],
        cwd=project,
        capture_output=True,
        text=True,
        env=dict(ocx.env),
        check=False,
    )
    assert report.returncode == EXIT_SUCCESS, report.stderr
    names = {entry["name"] for entry in json.loads(report.stdout)["binaries"]}
    assert "roottool" in names, (
        f"precondition: the claim is admitted, so `--shell` had something to leak; got {names}"
    )


def test_env_shell_output_excludes_binaries_and_entrypoints(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``--shell`` stays the eval-safe channel only — a declared ``binaries``
    claim never leaks into it (ADR §4: both sinks return before ``EnvVars``
    is even constructed)."""
    project, _pkg = _make_project_with_binaries(
        ocx, tmp_path, "shellnoleak", binaries=["roottool"], bin_name="roottool"
    )

    result = run_in(ocx, project, "env", "--shell=bash")

    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "export" in result.stdout, result.stdout
    assert "binaries" not in result.stdout.lower(), result.stdout
    assert "roottool" not in result.stdout, result.stdout


def test_env_ci_github_output_excludes_binaries_and_entrypoints(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``--ci=github`` stays a CI persistence sink only — a declared ``binaries``
    claim never leaks into the ``$GITHUB_ENV`` / ``$GITHUB_PATH`` sink files
    (ADR §4: both sinks return before ``EnvVars`` is even constructed)."""
    project, _pkg = _make_project_with_binaries(
        ocx, tmp_path, "cighnoleak", binaries=["roottool"], bin_name="roottool"
    )

    github_path = tmp_path / "cigh_github_path"
    github_env = tmp_path / "cigh_github_env"
    github_path.write_text("")
    github_env.write_text("")

    result = run_in(
        ocx,
        project,
        "env",
        "--ci=github",
        env_extra={
            "GITHUB_ACTIONS": "true",
            "GITHUB_PATH": str(github_path),
            "GITHUB_ENV": str(github_env),
        },
    )

    assert result.returncode == EXIT_SUCCESS, result.stderr
    sink_text = github_path.read_text() + github_env.read_text()
    assert "binaries" not in sink_text.lower(), sink_text
    assert "roottool" not in sink_text, sink_text


def test_env_plain_shows_hint_when_binaries_present(ocx: OcxRunner, tmp_path: Path) -> None:
    """Decision C: the plain ``entries`` table stays byte-stable; a hint line
    below it announces binary/entrypoint availability when the admitted set
    carries any claims."""
    project, _pkg = _make_project_with_binaries(
        ocx, tmp_path, "planthint", binaries=["roottool"], bin_name="roottool"
    )

    result = run_in(ocx, project, "env")

    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "roottool" in result.stdout, result.stdout
    assert "available" in result.stdout.lower(), result.stdout


def test_env_plain_omits_hint_without_claims(ocx: OcxRunner, tmp_path: Path) -> None:
    """No hint line renders when the admitted set carries no binaries or
    entrypoints (the common case, unaffected by this feature).

    `--no-bin-scan` keeps the claim genuinely absent despite an
    interface-visible executable in `bin/` — Auto mode (the default) would
    otherwise fill it, which is exactly the behavior under test elsewhere.
    """
    project, _fq = _make_project(ocx, tmp_path, "planthintless", no_bin_scan=True)

    result = run_in(ocx, project, "env")

    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "available" not in result.stdout.lower(), result.stdout


# ---------------------------------------------------------------------------
# The composing-emitter parity oracle (WP-12b; RUL-106, RUL-107)
# ---------------------------------------------------------------------------
#
# Three commands compose the *same* toolchain environment through
# `resolve_env_with_attribution`, and each hands it to the caller over its own
# channel: `ocx env` reports it, `ocx exec` puts it in a child process, and
# `ocx direnv export` writes it as POSIX source. One code path, three exits, so
# what has to be pinned is that the exits stay agreed — and, crucially, that
# each of them still *listens* to the two inputs that are allowed to change the
# answer (`pinned`) and to the one that is not (`activate`).
#
# Why this lives here and not in `test_env.py`: that file is the OCI/package
# tier (`EnvScope::Package`), where `toolchain_links()` returns `None`
# unconditionally — and `None` **is** the digest lane. A following-vs-pinned
# oracle written there would emit digest paths in *both* lanes and pass in
# either state (RUL-106). `ocx direnv export` is driven from here for the same
# reason it is a toolchain-tier emitter; `test_direnv.py` is not touched
# (RUL-107).
#
# The lane lever is the **flag**, never a `pinned = …` file flip plus a
# re-pull: flipping the file suppresses the link pass entirely, so the next
# lane would consult links the previous render left stale, and the oracle would
# compare one lane against a fixture artefact.


def _real_dirs(directories: list[str]) -> list[str]:
    """The identities of ``directories`` — what they name, not how they spell it."""
    return [os.path.realpath(directory) for directory in directories]


def _env_path_dirs(
    ocx: OcxRunner, project: Path, *args: str, extra_env: dict[str, str] | None = None
) -> list[str]:
    """``ocx env``'s composed ``PATH`` directories, as spelled.

    Read off the structured report: the emitted shell source says the same
    thing, but a substring search over it can be satisfied by the command text
    the stream carries rather than by a composed value.
    """
    result = run_in(ocx, project, "--format", "json", "env", *args, env_extra=extra_env)
    assert result.returncode == EXIT_SUCCESS, f"`ocx env` failed:\n{result.stderr}"
    payload = json.loads(result.stdout)
    return [entry["value"] for entry in payload["items"] if entry["key"] == "PATH"]


def _exec_path_dirs(
    ocx: OcxRunner, project: Path, *args: str, extra_env: dict[str, str] | None = None
) -> list[str]:
    """What ``ocx exec`` **contributes** to a child's ``PATH``, as spelled.

    The child sees the composition prepended to the ambient value, so the
    ambient segments are subtracted rather than an ordering being assumed —
    `ocx env` has no ambient half to report and the two lists would otherwise
    never be comparable.
    """
    # Not `printenv`: on Windows that is an MSYS binary and rewrites `C:\x;…` to `/c/x:…`.
    reader = [sys.executable, "-c", "import os; print(os.environ['PATH'])"]
    result = run_in(ocx, project, "exec", *args, "--", *reader, env_extra=extra_env)
    assert result.returncode == EXIT_SUCCESS, f"`ocx exec` failed:\n{result.stderr}"
    ambient = set((extra_env or {}).get("PATH", ocx.env["PATH"]).split(os.pathsep))
    return [segment for segment in result.stdout.strip().split(os.pathsep) if segment and segment not in ambient]


def _direnv_path_dirs(
    ocx: OcxRunner, project: Path, *args: str, extra_env: dict[str, str] | None = None
) -> list[str]:
    """``ocx direnv export``'s composed ``PATH`` directories, as spelled.

    This emitter has no structured form — ``--format json`` is ignored, because
    its product *is* shell source for direnv to evaluate — so the values are
    read out of the stream. Safe here in a way it would not be inside a shell
    session: this is the command's own stdout, which carries only what it
    emitted, never a shell's echo of the command that produced it.
    """
    result = run_in(ocx, project, "direnv", "export", *args, env_extra=extra_env)
    assert result.returncode == EXIT_SUCCESS, f"`ocx direnv export` failed:\n{result.stderr}"
    return _re_te.findall(r"__ocx_p='([^']*)'", result.stdout)


_COMPOSING_EMITTERS = {
    "env": _env_path_dirs,
    "exec": _exec_path_dirs,
    "direnv-export": _direnv_path_dirs,
}


def test_env_and_exec_agree_in_both_lanes(ocx: OcxRunner, tmp_path: Path) -> None:
    """C-070: one composer, two exits, two lanes — and the lanes stay distinct.

    String equality between ``ocx env`` and ``ocx exec`` would be nearly
    tautological (they share ``resolve_env_with_attribution``) *and* a spelling
    comparison, so the oracle is built from three assertions that fail for
    different reasons:

    * **identity parity** — the two emitters' directories are equal after
      ``realpath``, per lane. This is the property a caller has: whichever
      command they reach for, the same content is on ``PATH``.
    * **a mandatory raw-spelling difference** — ``--pinned`` and ``--no-pinned``
      must produce *different strings* for each emitter. Without it the whole
      row passes when one lane is never selected: ``<home>/<group>/<entry>`` is
      a symlink into the package store, so the following lane and the pinned
      lane ``realpath`` to the **same** directory and identity parity alone
      cannot tell "both lanes work" from "the flag is ignored".
    * **structure** — the following lane names paths under the resolved
      toolchain home; the pinned lane names digest paths in the package store
      and nothing under the home.
    """
    project = locked_project(ocx, tmp_path, label="oracle")
    home = str(resolved_toolchain_home(ocx, project.directory))
    store = str(Path(ocx.env["OCX_HOME"]) / "packages")

    lanes = {
        lane: {name: reader(ocx, project.directory, lane) for name, reader in (("env", _env_path_dirs), ("exec", _exec_path_dirs))}
        for lane in ("--no-pinned", "--pinned")
    }
    for lane, emitters in lanes.items():
        for name, directories in emitters.items():
            assert directories, f"`ocx {name} {lane}` composed no PATH directory at all; the row would be vacuous"

    for lane, emitters in lanes.items():
        assert _real_dirs(emitters["env"]) == _real_dirs(emitters["exec"]), (
            f"`ocx env` and `ocx exec` must name the same content in the {lane} lane: "
            f"env={emitters['env']} exec={emitters['exec']}"
        )

    for name in ("env", "exec"):
        following = lanes["--no-pinned"][name]
        pinned = lanes["--pinned"][name]
        assert following != pinned, (
            f"`ocx {name}` produced the same strings for both lanes, so one of `--pinned` / "
            f"`--no-pinned` was never selected and every equality above is vacuous: {following}"
        )
        assert _real_dirs(following) == _real_dirs(pinned), (
            f"the two lanes are two spellings of one content; `ocx {name}` made them different "
            f"directories: following={following} pinned={pinned}"
        )
        assert all(directory.startswith(home + os.sep) for directory in following), (
            f"the following lane must go through the toolchain home: {following}"
        )
        assert all(directory.startswith(store + os.sep) for directory in pinned), (
            f"the pinned lane must name digest paths in the package store: {pinned}"
        )
        assert not any(directory.startswith(home + os.sep) for directory in pinned), (
            f"the pinned lane must consult no `<group>/<entry>` link: {pinned}"
        )


@pytest.mark.parametrize("emitter", sorted(_COMPOSING_EMITTERS))
def test_the_activate_mode_is_not_an_input_to_the_composing_emitters(
    ocx: OcxRunner, tmp_path: Path, emitter: str
) -> None:
    """``activate`` decides what a *shell prompt* does, never what a command composes.

    ``ocx env``, ``ocx exec`` and ``ocx direnv export`` are asked explicitly;
    the ``activate`` ladder governs the per-prompt session, and a composer that
    consulted it would make ``activate = "none"`` silently empty an explicit
    ``ocx exec``.

    The positive half is asserted from the binary, not assumed: ``ocx shell
    state`` reports the **effective** mode past the whole ladder, and it must
    read back as the value this run set. Without that, three identical results
    would also be what a lever that never moved produces. The project states no
    ``activate`` key of its own, because C-007 makes the file tier win and would
    make the environment lever inert.
    """
    project = locked_project(ocx, tmp_path, label="modefree")
    assert "activate" not in (project.directory / "ocx.toml").read_text(), (
        "the fixture must state no `activate` key, or the file tier wins and the lever is inert"
    )
    reader = _COMPOSING_EMITTERS[emitter]

    observed: dict[str, list[str]] = {}
    for mode in ("env", "bin", "none"):
        extra_env = {"OCX_TOOLCHAIN_ACTIVATE": mode}
        state = run_in(
            ocx, project.directory, "--format", "json", "shell", "state", env_extra=extra_env
        )
        assert state.returncode == EXIT_SUCCESS, f"`ocx shell state` failed:\n{state.stderr}"
        assert json.loads(state.stdout)["activate"] == mode, (
            f"the lever did not move: `ocx shell state` reports "
            f"{json.loads(state.stdout)['activate']!r} while OCX_TOOLCHAIN_ACTIVATE={mode!r}"
        )
        observed[mode] = _real_dirs(reader(ocx, project.directory, extra_env=extra_env))

    assert observed["env"], f"`ocx {emitter}` composed nothing, so the comparison below is vacuous"
    assert observed["env"] == observed["bin"] == observed["none"], (
        f"`ocx {emitter}` must compose the same environment in every activate mode: {observed}"
    )


# ---------------------------------------------------------------------------
# `--with`: packages outside ocx.toml, layered for one invocation
# ---------------------------------------------------------------------------


def _publish_extra(ocx: OcxRunner, tmp_path: Path, label: str, bin_name: str = "extra") -> str:
    repo = f"t_{uuid4().hex[:8]}_{label}"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=[bin_name])
    return f"{ocx.registry}/{repo}:1.0.0"


def test_env_and_exec_with_compose_the_same_extra_package(ocx: OcxRunner, tmp_path: Path) -> None:
    """`--with` is a per-invocation layer: env and exec compose the same dirs in the same order, the project's first, nothing is written."""
    project, _ = _make_project(ocx, tmp_path, "with_base")
    extra = _publish_extra(ocx, tmp_path, "with_extra")
    manifest_before = (project / "ocx.toml").read_bytes()
    lock_before = (project / "ocx.lock").read_bytes()

    baseline = _env_path_dirs(ocx, project)
    with_env = _env_path_dirs(ocx, project, "--with", extra)
    with_exec = _exec_path_dirs(ocx, project, "--with", extra)

    assert len(with_env) > len(baseline), "`--with` added no PATH directory; the oracle would be vacuous"
    # `ocx env` lists PATH entries in application order (each prepends, the last leads);
    # `ocx exec` reports the resulting order, leading directory first.
    env_priority = _real_dirs(with_env)[::-1]
    assert env_priority == _real_dirs(with_exec), f"env={with_env} exec={with_exec}"
    assert env_priority[: len(baseline)] == _real_dirs(baseline)[::-1], "`--with` dirs precede the project's"
    assert (project / "ocx.toml").read_bytes() == manifest_before
    assert (project / "ocx.lock").read_bytes() == lock_before


def test_with_package_loses_a_binary_name_clash_to_the_project_tool(ocx: OcxRunner, tmp_path: Path) -> None:
    """A `--with` package exposing a project tool's binary name does not shadow it, in exec or env."""
    project, _ = _make_project(ocx, tmp_path, "clash_base", bin_name="clash")
    extra = _publish_extra(ocx, tmp_path, "clash_extra", bin_name="clash")

    baseline = _real_dirs(_env_path_dirs(ocx, project))
    with_env = _real_dirs(_env_path_dirs(ocx, project, "--with", extra))
    assert len(with_env) > len(baseline), "`--with` added no PATH directory; the oracle would be vacuous"
    # Application order: the last entry leads PATH, and it must be the project's.
    assert with_env[-1] == baseline[-1], f"env: a `--with` dir leads the project's: {with_env}"

    # `shutil.which` honours `PATHEXT`, so the Windows `clash.bat` launcher resolves as `clash` does on POSIX.
    which = "import shutil, sys; sys.stdout.write(shutil.which('clash') or '')"
    result = run_in(ocx, project, "exec", "--with", extra, "--", sys.executable, "-c", which)
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert result.stdout, "`clash` is not on the exec PATH"
    resolved = os.path.realpath(os.path.dirname(result.stdout))
    assert resolved == baseline[-1], f"exec resolved `clash` from {resolved}, project dir is {baseline[-1]}"


def test_with_malformed_identifier_exits_64(ocx: OcxRunner, tmp_path: Path) -> None:
    """A `--with` value that is not an identifier is a usage error naming that value, on both commands."""
    project, _ = _make_project(ocx, tmp_path, "with_bad")
    for command in (("env",), ("exec", "--", "true")):
        args = (command[0], "--with", "::bad::", *command[1:])
        result = run_in(ocx, project, *args)
        assert result.returncode == EXIT_USAGE, f"`ocx {command[0]} --with ::bad::`: {result.stderr}"
        assert "::bad::" in result.stderr, f"stderr must name the rejected identifier: {result.stderr}"


def _publish_tagged_script(ocx: OcxRunner, tmp_path: Path, repo: str, tag: str, bin_name: str) -> str:
    """Publish `repo:tag` whose `bin_name` prints a per-version marker, so a run shows which version won."""
    return make_package(ocx, repo, tag, tmp_path, cascade=False, bins=[bin_name]).marker


def test_exec_with_overrides_a_project_binding_of_the_same_repository(ocx: OcxRunner, tmp_path: Path) -> None:
    """`--with hello:2.0.0` replaces the project's `hello:1.0.0` for one run instead of being refused."""
    repo = f"t_{uuid4().hex[:8]}_override"
    marker_v1 = _publish_tagged_script(ocx, tmp_path, repo, "1.0.0", "hello")
    marker_v2 = _publish_tagged_script(ocx, tmp_path, repo, "2.0.0", "hello")
    assert marker_v1 != marker_v2
    project = tmp_path / "proj_override"
    project.mkdir()
    write_ocx_toml(project, f'[tools]\nhello = "{ocx.registry}/{repo}:1.0.0"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS
    manifest_before = (project / "ocx.toml").read_bytes()
    lock_before = (project / "ocx.lock").read_bytes()

    plain = run_in(ocx, project, "exec", "--", "hello")
    assert plain.returncode == EXIT_SUCCESS, plain.stderr
    assert plain.stdout.strip() == marker_v1

    overridden = run_in(ocx, project, "exec", "--with", f"{ocx.registry}/{repo}:2.0.0", "--", "hello")
    assert overridden.returncode == EXIT_SUCCESS, overridden.stderr
    assert overridden.stdout.strip() == marker_v2, f"`--with` must win the same-repository clash: {overridden.stdout}"

    exported = run_in(
        ocx, project, "env", "--with", f"{ocx.registry}/{repo}:2.0.0", "--shell=sh"
    )
    assert exported.returncode == EXIT_SUCCESS, exported.stderr
    assert (project / "ocx.toml").read_bytes() == manifest_before
    assert (project / "ocx.lock").read_bytes() == lock_before


def test_env_with_under_no_pull_warns_and_omits_an_uninstalled_package(ocx: OcxRunner, tmp_path: Path) -> None:
    """`--no-pull` keeps a `--with` package that is not installed out of the env, with a warning, exit 0."""
    project, _ = _make_project(ocx, tmp_path, "with_nopull")
    extra = _publish_extra(ocx, tmp_path, "with_nopull_extra")
    baseline = _env_path_dirs(ocx, project, "--no-pull")

    result = run_in(ocx, project, "--format", "json", "env", "--with", extra, "--no-pull")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "not installed" in result.stderr, f"the omitted `--with` package must be warned about: {result.stderr}"
    composed = [entry["value"] for entry in json.loads(result.stdout)["items"] if entry["key"] == "PATH"]
    assert composed == baseline, "an omitted `--with` package must add no PATH directory"

    installed = _env_path_dirs(ocx, project, "--with", extra)
    assert len(installed) > len(baseline), "without `--no-pull` the same `--with` package installs and composes"


def test_global_env_with_composes_like_global_exec(ocx: OcxRunner, tmp_path: Path) -> None:
    """`ocx --global env --with X` composes X as `ocx --global exec --with X` does, the global tool leading."""
    base = f"t_{uuid4().hex[:8]}_gwith_base"
    make_package(ocx, base, "1.0.0", tmp_path, cascade=False, bins=["tool"])
    extra = _publish_extra(ocx, tmp_path, "gwith_extra")
    empty = tmp_path / "no_project"
    empty.mkdir()
    assert run_in(ocx, empty, "--global", "add", f"{ocx.registry}/{base}:1.0.0").returncode == EXIT_SUCCESS

    def global_env_dirs(*args: str) -> list[str]:
        result = run_in(ocx, empty, "--global", "--format", "json", "env", *args)
        assert result.returncode == EXIT_SUCCESS, result.stderr
        return [entry["value"] for entry in json.loads(result.stdout)["items"] if entry["key"] == "PATH"]

    baseline = global_env_dirs()
    with_env = global_env_dirs("--with", extra)
    assert len(with_env) > len(baseline), "`--global env --with` dropped the extra package"

    reader = [sys.executable, "-c", "import os; print(os.environ['PATH'])"]
    executed = run_in(ocx, empty, "--global", "exec", "--with", extra, "--", *reader)
    assert executed.returncode == EXIT_SUCCESS, executed.stderr
    exec_dirs = [segment for segment in executed.stdout.strip().split(os.pathsep) if segment]
    assert _real_dirs(with_env)[::-1] == _real_dirs(exec_dirs)[: len(with_env)], (
        f"env={with_env} exec={exec_dirs}"
    )
    assert _real_dirs(with_env)[-1] == _real_dirs(baseline)[-1], "the global toolchain's directory must lead PATH"


# ---------------------------------------------------------------------------
# Live bash sessions: assertions run inside bash, in the form bash reports paths,
# with `cygpath -u` (PATH_HELPERS) converting the expected directory under Git Bash.
# ---------------------------------------------------------------------------

_SESSION_TIMEOUT = 120


def _bash_session(
    ocx: OcxRunner, tmp_path: Path, body: str, *, cwd: Path, extra_env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[str]:
    """Run ``body`` as a script in a real bash, by absolute path, bounded by a timeout."""
    bash = bash_executable()
    assert bash is not None, "bash is required (Git for Windows' bash on Windows); none was found"
    env = git_bash_env(dict(ocx.env), bash)
    env["OCX_BIN"] = str(ocx.binary)
    env.update(extra_env or {})
    script = tmp_path / f"session-{uuid4().hex[:8]}.sh"
    script.write_text(PATH_HELPERS + body, encoding="utf-8", newline="\n")
    return subprocess.run(
        [bash, "--norc", script.as_posix()],
        cwd=cwd,
        capture_output=True,
        text=True,
        env=env,
        check=False,
        timeout=_SESSION_TIMEOUT,
    )


@pytest.mark.smoke
def test_bash_activation_stream_sources_cleanly(ocx: OcxRunner, tmp_path: Path) -> None:
    """The ``self activate --shell=bash`` stream evaluates in a real bash without noise.

    The flags are the ones ``env.sh`` passes. After the evaluation: nothing on
    stderr, ``ocx`` is a shell function that runs the binary, every ``PATH``
    segment the stream added is absolute as bash sees it (never a bare drive
    letter such as ``C``, never a backslash path), and the directory holding the
    binary under test is on ``PATH``.
    """
    # The stream names the installed binary (`ocx self setup` puts it there); seed it.
    installed = Path(ocx.env["OCX_HOME"]) / "symlinks" / "ocx.sh" / "ocx" / "cli" / "current" / "content" / "bin"
    installed.mkdir(parents=True)
    shutil.copy2(ocx.binary, installed / ocx.binary.name)
    body = f"""\
__before="$PATH"
__stream="$("$OCX_BIN" self activate --shell=bash --no-completion --interactive 2>/dev/null)"
printf '@@stream_rc@@%s\\n' "$?"
eval "$__stream"
printf '@@ocx_kind@@%s\\n' "$(type -t ocx)"
ocx version >/dev/null
printf '@@ocx_rc@@%s\\n' "$?"
__bad=""
__IFS="$IFS"
IFS=:
for __seg in $PATH; do
    case ":$__before:" in
        *":$__seg:"*) ;;
        *) case "$__seg" in /*) ;; *) __bad="$__bad[$__seg]" ;; esac ;;
    esac
    case "$__seg" in
        [A-Za-z]|\\\\*) __bad="$__bad[$__seg]" ;;
    esac
done
IFS="$__IFS"
printf '@@bad@@%s\\n' "$__bad"
if _has_dir {matrix.quote("bash", str(installed))}; then __on=yes; else __on=no; fi
printf '@@bindir@@%s\\n' "$__on"
"""
    result = _bash_session(ocx, tmp_path, body, cwd=tmp_path)
    probes = matrix.probes(result.stdout)
    detail = f"rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
    assert probes.get("stream_rc") == "0", f"`ocx self activate --shell=bash` must succeed\n{detail}"
    assert result.stderr == "", f"evaluating the stream must print nothing on stderr\n{detail}"
    assert probes.get("ocx_kind") == "function", f"`ocx` must be a shell function after the stream\n{detail}"
    assert probes.get("ocx_rc") == "0", f"`ocx version` through the function must exit 0\n{detail}"
    assert probes.get("bad") == "", f"the stream added a non-absolute or drive-colon PATH segment\n{detail}"
    assert probes.get("bindir") == "yes", f"the directory holding the installed ocx must be on PATH after the stream\n{detail}"


def test_bash_project_toolchain_path_round_trip(ocx: OcxRunner, tmp_path: Path) -> None:
    """Entering a project puts its tool directory on ``PATH``; leaving restores ``PATH`` exactly.

    One bash session runs the reconcile step the per-prompt hook runs: outside
    (baseline), inside the project (directory present), outside again
    (directory gone, ``PATH`` byte-identical to the baseline, so segment order
    is preserved). Presence is read by directory, not ``command -v``, because
    the fixture tools are ``.bat`` files on Windows.
    """
    project = locked_project(ocx, tmp_path, label="gb")
    outside = tmp_path / "outside"
    outside.mkdir()
    tool_dir = str(resolved_toolchain_bin(ocx, project.directory))
    quoted = matrix.quote("bash", tool_dir)

    body = "\n".join(
        [
            matrix.header("bash", ocx.binary),
            matrix.cd_to("bash", outside),
            matrix.prompt("bash"),
            '__baseline="$PATH"',
            "if _has_dir " + quoted + "; then __pre=yes; else __pre=no; fi",
            matrix.cd_to("bash", project.directory),
            matrix.prompt("bash"),
            '__first="$PATH"',
            matrix.prompt("bash"),
            'if [ "$PATH" = "$__first" ]; then __stable=yes; else __stable=no; fi',
            "if _has_dir " + quoted + "; then __in=yes; else __in=no; fi",
            matrix.cd_to("bash", outside),
            matrix.prompt("bash"),
            "if _has_dir " + quoted + "; then __out=yes; else __out=no; fi",
            'if [ "$PATH" = "$__baseline" ]; then __same=yes; else __same=no; fi',
            matrix.probe("bash", "pre", "__pre"),
            matrix.probe("bash", "out", "__out"),
            matrix.probe("bash", "same", "__same"),
            matrix.probe("bash", "inside", "__in"),
            matrix.probe("bash", "stable", "__stable"),
        ]
    )
    result = _bash_session(
        ocx, tmp_path, body, cwd=outside, extra_env={"OCX_TOOLCHAIN_ACTIVATE": "bin"}
    )
    probes = matrix.probes(result.stdout)
    detail = (
        f"rc={result.returncode}\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        f"\ntool dir (native): {tool_dir}"
    )
    assert result.returncode == EXIT_SUCCESS, f"the bash session must exit 0\n{detail}"
    assert probes.get("pre") == "no", f"the tool directory must not be on PATH before entering\n{detail}"
    assert probes.get("inside") == "yes", f"entering the project must put its tool directory on PATH\n{detail}"
    assert probes.get("stable") == "yes", f"a second prompt inside the project must not change PATH\n{detail}"
    assert probes.get("out") == "no", f"leaving the project must remove its tool directory from PATH\n{detail}"
    assert probes.get("same") == "yes", f"leaving must restore PATH to the pre-entry value, order included\n{detail}"


@pytest.mark.parametrize("surface", ["plain", "json", "shell", "ci"])
def test_default_respects_caller(ocx: OcxRunner, tmp_path: Path, unique_repo: str, surface: str) -> None:
    """A ``default`` env row sets its variable only when the caller has not: with the
    variable unset the output carries the package value as a ``constant``; with it set
    (even empty) no row or export line for the key appears on any output form."""
    var_name = f"T_{unique_repo.upper().replace('-', '_')}_LICENSE_FILE"
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path, cascade=False,
        env=[{"key": var_name, "type": "default", "value": "/opt/license.dat", "visibility": "public"}],
    )
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"
    project = tmp_path / "proj_default"
    project.mkdir()
    write_ocx_toml(project, f'[tools]\ntool = "{fq}"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    github_path = tmp_path / "default_github_path"
    github_env = tmp_path / "default_github_env"

    def run(caller_value: str | None) -> tuple[subprocess.CompletedProcess[str], str]:
        github_path.write_text("")
        github_env.write_text("")
        env_extra = {"GITHUB_ACTIONS": "true", "GITHUB_PATH": str(github_path), "GITHUB_ENV": str(github_env)}
        if caller_value is not None:
            env_extra[var_name] = caller_value
        args = {
            "plain": ["env"],
            "json": ["--format", "json", "env"],
            "shell": ["env", "--shell=bash"],
            "ci": ["env", "--ci=github"],
        }[surface]
        result = run_in(ocx, project, *args, env_extra=env_extra)
        assert result.returncode == EXIT_SUCCESS, result.stderr
        output = github_env.read_text() if surface == "ci" else result.stdout
        return result, output

    _, unset_output = run(None)
    assert var_name in unset_output, f"the default must apply when the caller has no value:\n{unset_output}"
    assert "/opt/license.dat" in unset_output, f"the declared value must be carried:\n{unset_output}"
    if surface == "shell":
        exports = [ln for ln in unset_output.splitlines() if ln.startswith(f"export {var_name}=")]
        assert len(exports) == 1 and "/opt/license.dat" in exports[0], unset_output
    if surface == "json":
        rows = [e for e in json.loads(unset_output)["items"] if e["key"] == var_name]
        assert [e["kind"] for e in rows] == ["constant"], rows
        assert rows[0]["value"] == "/opt/license.dat"

    for caller_value in ("caller", ""):
        _, set_output = run(caller_value)
        assert var_name not in set_output, (
            f"a caller-set variable (value {caller_value!r}) must block the default:\n{set_output}"
        )


def test_default_precedence_project_over_package_and_constant_over_both(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """Per key: a package ``constant`` beats every default, and a project ``[env]``
    default (declared after the package) beats the package's default."""
    prefix = f"T_{unique_repo.upper().replace('-', '_')}"
    contested, pinned = f"{prefix}_CONTESTED", f"{prefix}_PINNED"
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path, cascade=False,
        env=[
            {"key": contested, "type": "default", "value": "package", "visibility": "public"},
            {"key": pinned, "type": "constant", "value": "constant", "visibility": "public"},
        ],
    )
    fq = f"{ocx.registry}/{unique_repo}:1.0.0"
    project = tmp_path / "proj_default_precedence"
    project.mkdir()
    write_ocx_toml(
        project,
        f'[tools]\ntool = "{fq}"\n\n[env]\n'
        f'{contested} = {{ type = "default", value = "project" }}\n'
        f'{pinned} = {{ type = "default", value = "project" }}\n',
    )
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    result = run_in(ocx, project, "--format", "json", "env")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    rows = json.loads(result.stdout)["items"]
    values = {key: [e["value"] for e in rows if e["key"] == key] for key in (contested, pinned)}
    assert values[contested] == ["project"], rows
    assert values[pinned] == ["constant"], rows


def test_env_flag_default_with_a_separator_exits_usage(ocx: OcxRunner, tmp_path: Path) -> None:
    """``--env K:default:,=v`` is refused: a default takes no separator."""
    project, _ = _make_project(ocx, tmp_path, "default_sep_flag")
    result = run_in(ocx, project, "env", "--env", "K:default:,=v")
    assert result.returncode == EXIT_USAGE, f"rc={result.returncode}\nstderr:\n{result.stderr}"


def test_project_env_default_with_a_separator_exits_config(ocx: OcxRunner, tmp_path: Path) -> None:
    """An ``ocx.toml`` ``[env]`` default carrying a ``separator`` is a config fault (78)."""
    project = tmp_path / "proj_default_sep_toml"
    project.mkdir()
    write_ocx_toml(project, '[env]\nK = { type = "default", value = "v", separator = "," }\n')
    result = run_in(ocx, project, "env")
    assert result.returncode == 78, f"rc={result.returncode}\nstderr:\n{result.stderr}"


def test_group_env_default_applies_when_the_group_is_selected(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """A ``default`` in ``[group.<name>.env]`` applies when that group is selected and
    the caller has no value; a caller value blocks it."""
    var_name = f"T_{unique_repo.upper().replace('-', '_')}_GROUP_DEFAULT"
    make_package(ocx, unique_repo, "1.0.0", tmp_path, cascade=False, bins=["tool"])
    project = tmp_path / "proj_group_default"
    project.mkdir()
    write_ocx_toml(
        project,
        f'[tools]\n\n[group.ci.tools]\ntool = "{ocx.registry}/{unique_repo}:1.0.0"\n\n'
        f'[group.ci.env]\n{var_name} = {{ type = "default", value = "grp" }}\n',
    )
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull", "-g", "ci").returncode == EXIT_SUCCESS

    unset = run_in(ocx, project, "--format", "json", "env", "-g", "ci")
    assert unset.returncode == EXIT_SUCCESS, unset.stderr
    rows = [e for e in json.loads(unset.stdout)["items"] if e["key"] == var_name]
    assert [e["value"] for e in rows] == ["grp"], rows

    blocked = run_in(ocx, project, "--format", "json", "env", "-g", "ci", env_extra={var_name: "caller"})
    assert blocked.returncode == EXIT_SUCCESS, blocked.stderr
    assert var_name not in blocked.stdout, blocked.stdout


def test_default_project_constant_beats_package_default_and_later_package_default_wins(
    ocx: OcxRunner, tmp_path: Path, unique_repo: str
) -> None:
    """A project ``constant`` beats a package ``default``; of two packages that each
    declare a ``default`` for one key, the later-declared package wins."""
    prefix = f"T_{unique_repo.upper().replace('-', '_')}"
    pinned, shared = f"{prefix}_PINNED", f"{prefix}_SHARED"
    repo_a, repo_b = f"{unique_repo}_a", f"{unique_repo}_b"
    for repo, tag in ((repo_a, "first"), (repo_b, "second")):
        make_package(
            ocx, repo, "1.0.0", tmp_path, cascade=False,
            env=[
                {"key": pinned, "type": "default", "value": tag, "visibility": "public"},
                {"key": shared, "type": "default", "value": tag, "visibility": "public"},
            ],
        )
    project = tmp_path / "proj_default_two_packages"
    project.mkdir()
    write_ocx_toml(
        project,
        f'[tools]\na = "{ocx.registry}/{repo_a}:1.0.0"\nb = "{ocx.registry}/{repo_b}:1.0.0"\n\n'
        f'[env]\n{pinned} = "project"\n',
    )
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "pull").returncode == EXIT_SUCCESS

    result = run_in(ocx, project, "--format", "json", "env")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    rows = json.loads(result.stdout)["items"]
    values = {key: [e["value"] for e in rows if e["key"] == key] for key in (pinned, shared)}
    assert values[pinned] == ["project"], rows
    assert values[shared] == ["second"], rows


def test_package_exec_refuses_a_command_without_the_terminator(ocx: OcxRunner, tmp_path: Path) -> None:
    """Without `--` the command word reads as another package and no command is left: exit 64."""
    repo = f"t_{uuid4().hex[:8]}_noterm"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["hello"])
    result = run_in(ocx, tmp_path, "package", "exec", f"{ocx.registry}/{repo}:1.0.0", "sh")
    assert result.returncode == 64, result.stderr
    assert "required" in result.stderr, result.stderr


def test_package_exec_flags_after_the_terminator_reach_the_child(ocx: OcxRunner, tmp_path: Path) -> None:
    """`-q` after `--` is the child's argument, not the global `--quiet`."""
    repo = f"t_{uuid4().hex[:8]}_childflag"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["hello"])
    result = run_in(
        ocx, tmp_path, "package", "exec", f"{ocx.registry}/{repo}:1.0.0", "--", "sh", "-c", "echo $1", "_", "-q"
    )
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert result.stdout.strip() == "-q"
