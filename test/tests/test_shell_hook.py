# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for shell activation — rewritten to the
Phase 5 contract (handshake_toolchain_cli.md §2/§5/§7).

Covers:
- ``ocx direnv export`` (unchanged, kept in full)
- Deleted commands (``ocx shell hook``, ``ocx shell init``) → exit 64
- Remote-flag safety for direnv export (shell hook gone → test direnv path only)
- Global toolchain activation via ``ocx --global env --shell=sh``
- B1: ``--global`` ⟂ ``--project`` conflict seam (clap exit 2 / UsageError)
- No-self-link GC invariant for global file
- W7: byte-stability characterisation test (written Phase 2 Specify)

Deleted behaviour that IS gone (no assertions):
- ``ocx shell hook`` per-prompt fingerprint/sentinel pattern
- ``ocx shell init`` static-file render
- ``_OCX_APPLIED`` sentinel
- PATH strip (``emit_global_path_strip``)

Tests 1-4: direnv export (kept verbatim from Phase 7 — still live)
Tests 5-12: shell hook / shell init → assert exit 64 (deleted commands)
Test 13: remote flag direnv export (kept)
Test 14: remote flag for shell hook → rewritten: assert shell hook exits 64
Test 15: shell hook empty applied → rewritten: assert exit 64
Test 16: direnv no lock (kept)
Test 17-18: top-level removed commands (kept)
Test 19: global departed → rewritten to new activation model
Test 20: shell init non-POSIX → rewritten: assert exit 64
W7: direnv byte-stability (kept, written Phase 2)
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path
from uuid import uuid4

import pytest

from src import shell_matrix as matrix
from src.helpers import bash_executable, make_package, write_ocx_toml
from src.runner import OcxRunner
from src.shell_eval import (
    PATH_HELPERS,
    git_bash_env,
    require_dirs_on_path,
    run_after_sourcing,
)
from src.toolchain_fixtures import run_in

# ---------------------------------------------------------------------------
# Exit code constants — mirror crates/ocx_lib/src/cli/exit_code.rs
# ---------------------------------------------------------------------------

EXIT_SUCCESS = 0
EXIT_USAGE = 64  # UsageError (sysexits EX_USAGE); also used for clap errors


# ---------------------------------------------------------------------------
# Helpers — co-located with tests (DAMP > DRY for acceptance tests).
# ---------------------------------------------------------------------------


def _ocx_cmd(ocx: OcxRunner, *args: str) -> list[str]:
    return [str(ocx.binary), *args]


def _run_lock(
    ocx: OcxRunner, cwd: Path, *extra: str
) -> subprocess.CompletedProcess[str]:
    return run_in(ocx, cwd, "lock", *extra)


def _run_pull(
    ocx: OcxRunner, cwd: Path, *extra: str
) -> subprocess.CompletedProcess[str]:
    return run_in(ocx, cwd, "pull", *extra)


def _published_tool(
    ocx: OcxRunner, tmp_path: Path, label: str, bin_name: str = "hello"
) -> tuple[str, str]:
    """Publish a single test package (one tag) and return ``(repo, tag)``."""
    short = uuid4().hex[:8]
    repo = f"t_{short}_hook_{label}"
    tag = "1.0.0"
    make_package(ocx, repo, tag, tmp_path, cascade=False, bins=[bin_name])
    return repo, tag


def _bash_syntax_ok(script: str) -> tuple[bool, str]:
    """Return ``(ok, stderr)`` after running ``bash -n -c <script>``."""
    bash = bash_executable()
    if bash is None:
        pytest.skip("bash required")
    proc = subprocess.run(
        [bash, "-n", "-c", script],
        capture_output=True,
        text=True, check=False,
    )
    return proc.returncode == 0, proc.stderr


# ---------------------------------------------------------------------------
# 1. direnv export emits valid bash exports for installed tools
# ---------------------------------------------------------------------------


def test_direnv_export_emits_bash_exports(ocx: OcxRunner, tmp_path: Path) -> None:
    """Project with installed tool → valid bash exports."""
    repo, tag = _published_tool(ocx, tmp_path, "bash_export")
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
hello = "{ocx.registry}/{repo}:{tag}"
""",
    )
    assert _run_lock(ocx, project).returncode == EXIT_SUCCESS
    assert _run_pull(ocx, project).returncode == EXIT_SUCCESS

    result = run_in(ocx, project, "direnv", "export")

    assert result.returncode == EXIT_SUCCESS, (
        f"direnv export must succeed; rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "export" in result.stdout, (
        f"expected at least one export line; got stdout:\n{result.stdout}"
    )
    ok, syn_err = _bash_syntax_ok(result.stdout)
    assert ok, f"direnv export output failed bash -n: {syn_err}\nstdout:\n{result.stdout}"


# ---------------------------------------------------------------------------
# 2. direnv export skips uninstalled tool with a stderr note
# ---------------------------------------------------------------------------


def test_direnv_export_skips_uninstalled_tool_with_stderr_note(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Missing tool under ``--no-pull`` → stderr ``# ocx: <name> not installed``.

    Two tools, only one pulled — under ``--no-pull`` the other gets a one-line
    stderr note and is silently dropped from stdout exports. (Without
    ``--no-pull`` the default now installs the missing tool on the store miss —
    that eager path is covered in ``test_direnv.py``.)
    """
    repo_installed, tag_installed = _published_tool(ocx, tmp_path, "ok", bin_name="alpha")
    repo_missing, tag_missing = _published_tool(ocx, tmp_path, "miss", bin_name="beta")
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_installed}:{tag_installed}"
beta = "{ocx.registry}/{repo_missing}:{tag_missing}"
""",
    )
    # ``lock --no-pull`` keeps the object store empty so we can hand-pick
    # which tool is materialised. Eager-default lock now uses ``pull_all``
    # (no candidate symlinks; project_context.rs::materialize_lock), so
    # under bare ``lock`` BOTH tools would be pre-warmed and ``find_plain``
    # would resolve ``beta`` — defeating the "only one pulled" precondition
    # this test asserts.
    assert _run_lock(ocx, project, "--no-pull").returncode == EXIT_SUCCESS
    assert (
        run_in(ocx, project, "package", "pull", f"{ocx.registry}/{repo_installed}:{tag_installed}").returncode
        == EXIT_SUCCESS
    )

    result = run_in(ocx, project, "direnv", "export", "--no-pull")

    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert "beta" in result.stderr, (
        f"missing-tool note must reference 'beta'; stderr:\n{result.stderr}"
    )
    assert "not installed" in result.stderr, (
        f"missing-tool note must say 'not installed'; stderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 3. direnv export with stale lock → stderr warning, exports use stale digests
# ---------------------------------------------------------------------------


def test_direnv_export_warns_on_stale_lock(ocx: OcxRunner, tmp_path: Path) -> None:
    """Stale lock → stderr warning, continue with stale digests.

    Distinct from ``ocx exec`` which exits 65 on stale lock. `direnv export`
    must NOT fail — interactive shells should keep working with the last
    known good environment until the user manually re-locks.
    """
    repo_a, tag_a = _published_tool(ocx, tmp_path, "stale_a", bin_name="alpha")
    repo_b, tag_b = _published_tool(ocx, tmp_path, "stale_b", bin_name="beta")
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
""",
    )
    assert _run_lock(ocx, project).returncode == EXIT_SUCCESS
    assert _run_pull(ocx, project).returncode == EXIT_SUCCESS

    # Mutate ocx.toml AFTER locking — declaration_hash now mismatches.
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
beta = "{ocx.registry}/{repo_b}:{tag_b}"
""",
    )

    result = run_in(ocx, project, "direnv", "export")

    assert result.returncode == EXIT_SUCCESS, (
        f"direnv export with stale lock must NOT fail (unlike ocx exec); "
        f"rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    stderr_lower = result.stderr.lower()
    assert "stale" in stderr_lower or "ocx.toml changed" in stderr_lower, (
        f"stale-lock warning expected on stderr; got:\n{result.stderr}"
    )
    assert "export" in result.stdout, (
        f"stale lock still emits exports based on locked digests; got:\n{result.stdout}"
    )


# ---------------------------------------------------------------------------
# 4. No project, no output
# ---------------------------------------------------------------------------


def test_direnv_export_no_project_emits_nothing(ocx: OcxRunner, tmp_path: Path) -> None:
    """No ocx.toml in tree → exit 0, nothing written."""
    empty = tmp_path / "no_project"
    empty.mkdir()

    result = run_in(
        ocx, empty, "direnv", "export",
        env_extra={"OCX_NO_PROJECT": "1"},
    )

    assert result.returncode == EXIT_SUCCESS, (
        f"no-project case must exit 0; rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "export" not in result.stdout, (
        f"no-project case must emit nothing; got stdout:\n{result.stdout}"
    )


# ---------------------------------------------------------------------------
# 5-8. shell hook → DELETED — assert exit 64 (unrecognised subcommand)
#
# Contract (handshake §2 / plan C4): ocx shell hook is removed. Clap
# unrecognised subcommand error → exit 64 (ocx maps clap errors to UsageError).
# ---------------------------------------------------------------------------


def test_shell_hook_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx shell hook`` is deleted → exit 64 + clap unrecognised-subcommand."""
    result = run_in(ocx, tmp_path, "shell", "hook", "--shell", "bash")

    assert result.returncode != EXIT_SUCCESS, (
        "ocx shell hook must fail (deleted); got exit 0"
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook must exit {EXIT_USAGE} (UsageError/clap); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "unrecognized" in result.stderr.lower() or "hook" in result.stderr.lower(), (
        f"expected clap unrecognized-subcommand stderr; got:\n{result.stderr}"
    )


def test_shell_hook_unchanged_fingerprint_emits_empty_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell hook`` with any ``_OCX_APPLIED`` value → exit 64 (deleted).

    The per-prompt fingerprint/sentinel mechanism (``_OCX_APPLIED``) is removed
    along with the command. No shell activation happens via this path.
    """
    result = run_in(
        ocx, tmp_path, "shell", "hook", "--shell", "bash",
        env_extra={"_OCX_APPLIED": "v1:" + "ab" * 32},
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


def test_shell_hook_changed_fingerprint_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell hook`` (any fingerprint change path) → exit 64 (deleted)."""
    result = run_in(ocx, tmp_path, "shell", "hook", "--shell", "bash")
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


def test_shell_hook_no_prior_applied_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell hook`` with no ``_OCX_APPLIED`` → exit 64 (deleted)."""
    env_no_applied = {k: v for k, v in ocx.env.items() if k != "_OCX_APPLIED"}
    cmd = _ocx_cmd(ocx, "shell", "hook", "--shell", "bash")
    result = subprocess.run(
        cmd,
        cwd=tmp_path,
        capture_output=True,
        text=True,
        env=env_no_applied, check=False,
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


def test_shell_hook_v2_payload_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell hook`` with forged ``v2:`` payload → exit 64 (deleted)."""
    forged = "v2:" + ("de" * 32)
    result = run_in(
        ocx, tmp_path, "shell", "hook", "--shell", "bash",
        env_extra={"_OCX_APPLIED": forged},
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 9-12. shell init → DELETED — assert exit 64
#
# Contract (handshake §2 / plan C4): ocx shell init is removed. The OCX
# installer now owns profile modification via $OCX_HOME/env.sh + block-marker.
# ---------------------------------------------------------------------------


def test_shell_init_bash_removed(ocx: OcxRunner) -> None:
    """``ocx shell init --shell bash`` → exit 64 (deleted)."""
    cmd = _ocx_cmd(ocx, "shell", "init", "--shell", "bash")
    result = subprocess.run(cmd, capture_output=True, text=True, env=ocx.env, check=False)

    assert result.returncode == EXIT_USAGE, (
        f"ocx shell init must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "unrecognized" in result.stderr.lower() or "init" in result.stderr.lower(), (
        f"expected clap unrecognized-subcommand stderr; got:\n{result.stderr}"
    )


def test_shell_init_zsh_removed(ocx: OcxRunner) -> None:
    """``ocx shell init --shell zsh`` → exit 64 (deleted)."""
    cmd = _ocx_cmd(ocx, "shell", "init", "--shell", "zsh")
    result = subprocess.run(cmd, capture_output=True, text=True, env=ocx.env, check=False)
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell init must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


def test_shell_init_fish_removed(ocx: OcxRunner) -> None:
    """``ocx shell init --shell fish`` → exit 64 (deleted)."""
    cmd = _ocx_cmd(ocx, "shell", "init", "--shell", "fish")
    result = subprocess.run(cmd, capture_output=True, text=True, env=ocx.env, check=False)
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell init must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


def test_shell_init_nushell_removed(ocx: OcxRunner) -> None:
    """``ocx shell init --shell nushell`` → exit 64 (deleted)."""
    cmd = _ocx_cmd(ocx, "shell", "init", "--shell", "nushell")
    result = subprocess.run(cmd, capture_output=True, text=True, env=ocx.env, check=False)
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell init must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 13. --remote flag does NOT force network for direnv export (security boundary)
# ---------------------------------------------------------------------------


def test_remote_flag_does_not_force_network_for_direnv_export(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``--remote direnv export`` with ``OCX_OFFLINE=1`` → still succeeds.

    The hook never contacts the registry regardless of ``--remote``;
    setting ``OCX_OFFLINE=1`` is the harness assertion that no network
    call was attempted (an offline-mode network call would exit non-zero).
    """
    repo, tag = _published_tool(ocx, tmp_path, "remote_hook")
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
hello = "{ocx.registry}/{repo}:{tag}"
""",
    )
    assert _run_lock(ocx, project).returncode == EXIT_SUCCESS
    assert _run_pull(ocx, project).returncode == EXIT_SUCCESS

    result = run_in(
        ocx, project, "--remote", "direnv", "export",
        env_extra={"OCX_OFFLINE": "1"},
    )

    assert result.returncode == EXIT_SUCCESS, (
        f"--remote + OCX_OFFLINE=1 must still succeed (hook never contacts "
        f"registry); rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "export" in result.stdout, (
        f"direnv export must still emit exports under --remote; got stdout:\n{result.stdout}"
    )


# ---------------------------------------------------------------------------
# 14. --remote flag for shell hook → DELETED (assert exit 64)
# ---------------------------------------------------------------------------


def test_remote_flag_does_not_force_network_for_shell_hook_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell hook`` (even with ``--remote``) → exit 64 (deleted).

    The shell hook command is removed. This test replaces the prior
    'remote-does-not-force-network-for-shell-hook' contract by asserting the
    command no longer exists.
    """
    result = run_in(
        ocx, tmp_path, "--remote", "shell", "hook", "--shell", "bash",
        env_extra={"OCX_OFFLINE": "1"},
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook (even with --remote) must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 15. Empty _OCX_APPLIED → deleted command exits 64
# ---------------------------------------------------------------------------


def test_shell_hook_empty_applied_treated_as_no_prior_state_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell hook`` with empty ``_OCX_APPLIED`` → exit 64 (deleted).

    The _OCX_APPLIED sentinel mechanism is removed along with the shell hook
    command. Any invocation exits 64.
    """
    result = run_in(
        ocx, tmp_path, "shell", "hook", "--shell", "bash",
        env_extra={"_OCX_APPLIED": ""},
    )
    assert result.returncode == EXIT_USAGE, (
        f"ocx shell hook must exit {EXIT_USAGE} (deleted); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 16. direnv export with ocx.toml but no ocx.lock
# ---------------------------------------------------------------------------


def test_direnv_export_missing_lock_present_toml_emits_stderr_and_exits_zero(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Project has ``ocx.toml`` but no ``ocx.lock`` → exit 0, stderr mentions lock.

    direnv export must NEVER fail the prompt cycle. A freshly cloned project
    (toml without lock) emits a one-line stderr note pointing at ``ocx lock``
    and produces no stdout exports.
    """
    repo, tag = _published_tool(ocx, tmp_path, "no_lock")
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
hello = "{ocx.registry}/{repo}:{tag}"
""",
    )
    # Deliberately skip `ocx lock` and `ocx pull`.

    result = run_in(ocx, project, "direnv", "export")

    assert result.returncode == EXIT_SUCCESS, (
        f"missing lock must NOT fail direnv export; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    assert "lock" in result.stderr.lower(), (
        f"stderr must mention 'lock' so the user knows what to run; "
        f"got:\n{result.stderr}"
    )
    assert "export" not in result.stdout, (
        f"missing lock must produce no exports; got stdout:\n{result.stdout}"
    )


# ---------------------------------------------------------------------------
# 17/18. Top-level hook-env and shell-hook must be removed (hard-fail)
# ---------------------------------------------------------------------------


def test_top_level_hook_env_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx hook-env`` must exit non-zero (clap unrecognized-subcommand error)."""
    result = run_in(ocx, tmp_path, "hook-env")

    assert result.returncode != 0, (
        f"ocx hook-env must fail with non-zero exit; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    assert result.returncode == EXIT_USAGE, (
        f"expected UsageError exit code {EXIT_USAGE}; got {result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    assert "unrecognized" in result.stderr.lower() or "hook-env" in result.stderr, (
        f"expected clap unrecognized-subcommand stderr mentioning 'hook-env'; got:\n"
        f"{result.stderr}"
    )


def test_top_level_shell_hook_removed(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx shell-hook`` must exit non-zero (clap unrecognized-subcommand error)."""
    result = run_in(ocx, tmp_path, "shell-hook")

    assert result.returncode != 0, (
        f"ocx shell-hook must fail with non-zero exit; rc={result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    assert result.returncode == EXIT_USAGE, (
        f"expected UsageError exit code {EXIT_USAGE}; got {result.returncode}\n"
        f"stderr:\n{result.stderr}"
    )
    assert "unrecognized" in result.stderr.lower() or "shell-hook" in result.stderr, (
        f"expected clap unrecognized-subcommand stderr mentioning 'shell-hook'; got:\n"
        f"{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 19. Global activation via `ocx --global env --shell=sh` (replaces departed
#     shell hook test — plan Phase 5 / handshake §4 / C6)
#
# Contract: `ocx --global add` records into global tier; `ocx --global env --shell=sh`
# emits POSIX export lines; eval them in a subshell → tool is on PATH.
# ---------------------------------------------------------------------------


def test_global_env_sh_activation_replaces_departed_hook(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Global activation via ``ocx --global env --shell=sh`` (handshake §4 / C6).

    Replaces the prior ``test_shell_hook_global_departed_clears_stale_state``
    which tested the deleted shell-hook command. The new contract:

    1. ``ocx --global add <pkg>`` records the tool in the global toolchain.
    2. ``ocx --global env --shell=sh`` emits POSIX ``export …`` lines.
    3. Eval the output in a subshell → the tool's bin dir is on PATH.
    4. Remove the tool (``ocx --global remove``).
    5. ``ocx --global env --shell=sh`` with no global toolchain → exit 0,
       empty output. The eval-safe ``--shell`` channel is the login exporter
       that runs on every shell start, so an empty toolchain is a silent no-op,
       not an error.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_gdepart"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=["gtool"])
    fq = f"{ocx.registry}/{repo}:1.0.0"

    # Add into the global tier.
    add = run_in(ocx, tmp_path, "--global", "add", fq)
    assert add.returncode == EXIT_SUCCESS, (
        f"add --global must succeed; stderr:\n{add.stderr}"
    )

    # `add --global` installs (creates candidate symlink) but does NOT set the
    # `current` symlink.  `resolve_global_current_env` requires `current` symlinks.
    # Select the package so it appears in `ocx env --global` output.
    sel = run_in(ocx, tmp_path, "package", "select", fq)
    assert sel.returncode == EXIT_SUCCESS, (
        f"package select must succeed after add --global; rc={sel.returncode}\nstderr:\n{sel.stderr}"
    )

    # `ocx --global env --shell=sh` must emit sourceable POSIX export lines.
    empty = tmp_path / "no_project"
    empty.mkdir()
    env_result = run_in(
        ocx, empty, "--global", "env", "--shell=sh",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert env_result.returncode == EXIT_SUCCESS, (
        f"ocx --global env --shell=sh must succeed; "
        f"rc={env_result.returncode}\nstderr:\n{env_result.stderr}"
    )
    assert "export PATH=" in env_result.stdout or "export" in env_result.stdout, (
        f"--global env --shell=sh must emit export lines; got:\n{env_result.stdout}"
    )

    # Source the output in a subshell → gtool bin dir on PATH.
    # Block A1 fix: use run_after_sourcing (temp-file + dot-operator) instead of
    # eval "..." to handle paths with spaces, $, ", !, and \ correctly.

    # Directory presence, not `command -v gtool`: the fixture tool is a `.bat` on Windows.
    report = run_in(
        ocx, empty, "--format", "json", "--global", "env",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert report.returncode == EXIT_SUCCESS, f"--format json --global env must succeed:\n{report.stderr}"
    path_dirs = [item["value"] for item in json.loads(report.stdout)["items"] if item["key"] == "PATH"]
    assert path_dirs, f"the composed env must carry a PATH entry; got:\n{report.stdout}"
    bash = bash_executable()
    assert bash is not None, "bash is required (Git for Windows' bash on Windows)"
    # The tool is a `.bat` on Windows, so `command -v` finds it only elsewhere.
    find_tool = "" if sys.platform == "win32" else 'command -v gtool || echo "NOT_FOUND"\n'
    check_result = run_after_sourcing(
        env_result.stdout,
        PATH_HELPERS + require_dirs_on_path(path_dirs) + "\n" + find_tool + "true",
        cwd=empty,
        env=git_bash_env(dict(ocx.env), bash),
        shell=bash,
    )
    assert check_result.returncode == EXIT_SUCCESS, (
        f"after sourcing --global env --shell=sh output, the gtool directory must be on PATH; "
        f"stdout:\n{check_result.stdout}\nstderr:\n{check_result.stderr}"
    )
    assert "NOT_FOUND" not in check_result.stdout, (
        f"after sourcing --global env --shell=sh output, gtool must be on PATH; "
        f"stdout:\n{check_result.stdout}\nstderr:\n{check_result.stderr}"
    )

    # Remove the tool — global toolchain is now empty (no tools, no current symlinks).
    remove = run_in(ocx, tmp_path, "--global", "remove", fq)
    assert remove.returncode == EXIT_SUCCESS, (
        f"remove --global must succeed; stderr:\n{remove.stderr}"
    )

    # After removal the global toolchain resolves to nothing. On the eval-safe
    # `--shell` channel (the login exporter, run on every shell start) that is a
    # silent no-op: exit 0, empty stdout. Erroring here would print a spurious
    # ERROR line on every shell after the last tool is removed (and break
    # `Invoke-Expression` on PowerShell). The non-`--shell` report path still
    # exits 64 — see test_env_global_no_toml_exits_64 in test_toolchain_env.py.
    env_empty = run_in(
        ocx, empty, "--global", "env", "--shell=sh",
        env_extra={"OCX_NO_PROJECT": "1"},
    )
    assert env_empty.returncode == EXIT_SUCCESS, (
        f"--global env --shell=sh after removing all tools must exit 0 (silent no-op); "
        f"got {env_empty.returncode}\nstderr:\n{env_empty.stderr}"
    )
    assert env_empty.stdout == "", (
        f"--global env --shell=sh with empty toolchain must emit nothing; got:\n{env_empty.stdout!r}"
    )


# ---------------------------------------------------------------------------
# 20. shell init non-POSIX → DELETED (assert exit 64)
# ---------------------------------------------------------------------------


def test_shell_init_non_posix_static_file_omits_global_prepend_removed(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx shell init --shell {fish,nushell,powershell,elvish}`` → exit 64 (deleted).

    The static per-shell init file model (Fish / Nushell / PowerShell / Elvish)
    is removed along with ``ocx shell init``. The replacement activation model
    is ``ocx --global env --shell=<family>`` (C5 / handshake §4).
    """
    for shell in ("fish", "nushell", "powershell", "elvish"):
        result = run_in(ocx, tmp_path, "shell", "init", "--shell", shell)
        assert result.returncode == EXIT_USAGE, (
            f"ocx shell init --shell {shell} must exit {EXIT_USAGE} (deleted); "
            f"got {result.returncode}\nstderr:\n{result.stderr}"
        )


# ---------------------------------------------------------------------------
# W7 — Run-to-run determinism guard: `ocx direnv export` byte-stability
#
# Proves that `ocx direnv export` produces byte-identical output on
# consecutive invocations against the same locked project (no non-determinism
# from ordering, timestamps, random UUIDs, etc.).  This guard is independent
# of any particular refactor — it remains a permanent regression fence.
# ---------------------------------------------------------------------------


def test_direnv_export_byte_stability_after_emit_lines_extraction(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx direnv export`` output is byte-identical across consecutive runs.

    This test proves run-to-run determinism: given the same locked project,
    two back-to-back ``ocx direnv export`` invocations must produce exactly
    the same bytes.  Any non-determinism (output ordering, stray timestamps,
    random IDs, non-reproducible quoting) is caught here.

    The name retains the historical ``emit_lines_extraction`` suffix;
    the assertion itself is a permanent determinism fence, not a pre/post-
    refactor identity check.

    Setup:
    1. Publish a package with one PATH-modifier and one CONSTANT-modifier
       env entry so both modifier paths are exercised in a single run.
    2. Lock + pull the project.
    3. Run ``ocx direnv export`` twice and assert byte-identical stdout.

    Shell is always ``Bash`` (``direnv_export.rs`` hardcodes ``Shell::Bash``
    and does not expose ``--shell``; that is part of the characterised
    contract — do not add a ``--shell`` flag to ``direnv export``).
    """
    from uuid import uuid4 as _uuid4

    from src.helpers import make_package as _make_package

    short = _uuid4().hex[:8]
    repo = f"t_{short}_w7stab"

    # Publish a package with explicit PATH + CONSTANT env entries so both
    # modifier kinds are exercised (full coverage of the emit loop).
    pkg_env = [
        {"key": "PATH", "type": "path", "required": True, "value": "${installPath}/bin", "visibility": "public"},
        {
            "key": repo.upper().replace("-", "_") + "_HOME",
            "type": "constant",
            "value": "${installPath}",
            "visibility": "public",
        },
    ]
    _make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, env=pkg_env)
    fq = f"{ocx.registry}/{repo}:1.0.0"

    project = tmp_path / "proj_w7"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f"[tools]\ntool = \"{fq}\"\n"
    )

    assert _run_lock(ocx, project).returncode == EXIT_SUCCESS, (
        "ocx lock must succeed for the W7 characterization fixture"
    )
    assert _run_pull(ocx, project).returncode == EXIT_SUCCESS, (
        "ocx pull must succeed for the W7 characterization fixture"
    )

    # First run: capture baseline output.
    first = run_in(ocx, project, "direnv", "export")
    assert first.returncode == EXIT_SUCCESS, (
        f"W7 baseline: direnv export must exit 0; stderr:\n{first.stderr}"
    )
    baseline = first.stdout
    assert "export" in baseline, (
        f"W7 baseline: expected at least one export line; got:\n{baseline!r}"
    )

    # Second run: output must be byte-identical (characterisation contract).
    second = run_in(ocx, project, "direnv", "export")
    assert second.returncode == EXIT_SUCCESS, (
        f"W7 second run: direnv export must exit 0; stderr:\n{second.stderr}"
    )
    assert second.stdout == baseline, (
        "W7 byte-stability: direnv export output is not deterministic across runs; "
        "output changed between the first and second invocation.\n"
        f"Expected:\n{baseline!r}\nGot:\n{second.stdout!r}"
    )


# `default` modifier: the per-prompt hook settles it against the live shell. A value the hook
# wrote on an earlier prompt must not block a refreshed default; one the user exported must.
# Driven through bash: the settling happens in the binary, not in the shell syntax.

_DEFAULT_KEY = "ACME_LICENSE_FILE"


def _default_block(value: str) -> str:
    return f'{_DEFAULT_KEY} = {{ type = "default", value = "{value}" }}\n'


class _HookArena:
    """One test's private home, project root and script directory."""

    def __init__(self, root: Path, ocx: Path) -> None:
        self.ocx = ocx
        self.home = root / "home"
        self.ocx_home = self.home / ".ocx"
        self.scripts = root / "scripts"
        self.projects = root / "projects"
        for directory in (self.home, self.scripts, self.projects):
            directory.mkdir(parents=True)
        candidate = self.ocx_home / "symlinks/ocx.sh/ocx/cli/current/content/bin" / self.ocx.name
        candidate.parent.mkdir(parents=True)
        matrix.seed_binary(self.ocx, candidate)
        self.bash = shutil.which("bash") or "/bin/bash"

    def env(self) -> dict[str, str]:
        return matrix.clean_env(self.home, self.bash, ocx_home=self.ocx_home)

    def project(self, name: str, value: str) -> Path:
        """Write (or rewrite) a project whose `[env]` declares the default, then lock it."""
        directory = self.projects / name
        matrix.write_project(directory, _default_block(value))
        done = matrix.run_lock(self.ocx, directory, self.env())
        assert done.returncode == 0, f"ocx lock must succeed for the fixture; stderr:\n{done.stderr}"
        return directory

    def session(self, fragments: list[str]) -> dict[str, str]:
        body = "\n".join([matrix.header("bash", self.ocx), *fragments])
        done = matrix.run_script(
            "bash", self.bash, body, cwd=self.projects, env=self.env(), script_dir=self.scripts
        )
        assert done.returncode == 0, f"session must exit 0\nstdout:\n{done.stdout}\nstderr:\n{done.stderr}"
        return matrix.probes(done.stdout)


@pytest.fixture
def hook_arena(tmp_path: Path, ocx_binary: Path) -> _HookArena:
    if sys.platform == "win32":
        pytest.skip("the hook cases drive bash, which needs a POSIX host")
    return _HookArena(tmp_path, ocx_binary)


def test_default_declaration_change_refreshes(hook_arena: _HookArena) -> None:
    """A default the hook wrote follows the project when `ocx.toml` is rewritten with a new value."""
    project = hook_arena.project("alpha", "v1")
    first = [matrix.cd_to("bash", project), matrix.prompt("bash"), matrix.probe("bash", "first", _DEFAULT_KEY)]
    # Rewrite the declaration under the running session, then run the next prompt.
    bump = (
        f"printf '[env]\\n{_DEFAULT_KEY} = {{ type = \"default\", value = \"v2\" }}\\n' > "
        f"{matrix.quote('bash', str(project / 'ocx.toml'))}"
    )
    seen = hook_arena.session(
        [*first, bump, matrix.prompt("bash"), matrix.probe("bash", "second", _DEFAULT_KEY)]
    )
    assert seen["first"] == "v1"
    assert seen["second"] == "v2", "the hook's own earlier value must not block the refreshed default"


def test_user_export_wins(hook_arena: _HookArena) -> None:
    """A value the user exports after activation survives every later prompt, and the leave."""
    project = hook_arena.project("alpha", "v1")
    outside = hook_arena.projects / "outside"
    outside.mkdir()
    bump = (
        f"printf '[env]\\n{_DEFAULT_KEY} = {{ type = \"default\", value = \"v2\" }}\\n' > "
        f"{matrix.quote('bash', str(project / 'ocx.toml'))}"
    )
    seen = hook_arena.session(
        [
            matrix.cd_to("bash", project),
            matrix.prompt("bash"),
            matrix.set_var("bash", _DEFAULT_KEY, "mine"),
            matrix.prompt("bash"),
            matrix.probe("bash", "after_prompt", _DEFAULT_KEY),
            bump,
            matrix.prompt("bash"),
            matrix.probe("bash", "after_bump", _DEFAULT_KEY),
            matrix.cd_to("bash", outside),
            matrix.prompt("bash"),
            matrix.probe("bash", "after_leave", _DEFAULT_KEY),
        ]
    )
    assert seen["after_prompt"] == "mine"
    assert seen["after_bump"] == "mine", "a later declaration change must not overwrite the user's value"
    assert seen["after_leave"] == "mine", "the retired record neither restores nor unsets the user's value"


def test_value_set_before_first_prompt_survives(hook_arena: _HookArena) -> None:
    """A value exported before the hook ever ran blocks the default, inside the project and after the leave."""
    project = hook_arena.project("alpha", "v1")
    outside = hook_arena.projects / "outside"
    outside.mkdir()
    seen = hook_arena.session(
        [
            matrix.set_var("bash", _DEFAULT_KEY, "pre"),
            matrix.cd_to("bash", project),
            matrix.prompt("bash"),
            matrix.probe("bash", "inside", _DEFAULT_KEY),
            matrix.cd_to("bash", outside),
            matrix.prompt("bash"),
            matrix.probe("bash", "outside", _DEFAULT_KEY),
        ]
    )
    assert seen["inside"] == "pre", "the first prompt must not overwrite a value the user already held"
    assert seen["outside"] == "pre", "the leave must not unset a value the hook never wrote"


def test_leave_unsets(hook_arena: _HookArena) -> None:
    """Leaving the project unsets the variable while it still holds the value the hook wrote."""
    project = hook_arena.project("alpha", "v1")
    outside = hook_arena.projects / "outside"
    outside.mkdir()
    seen = hook_arena.session(
        [
            matrix.cd_to("bash", project),
            matrix.prompt("bash"),
            matrix.probe("bash", "inside", _DEFAULT_KEY),
            matrix.cd_to("bash", outside),
            matrix.prompt("bash"),
            matrix.probe("bash", "outside", _DEFAULT_KEY),
        ]
    )
    assert seen["inside"] == "v1"
    assert seen["outside"] == matrix.ABSENT
