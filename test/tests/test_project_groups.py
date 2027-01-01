# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for per-group binding uniqueness and in-place project lock.

Two design contracts exercised:

1. **Per-group uniqueness**: the same binding name may coexist in the default
   ``[tools]`` table AND in named ``[group.*]`` tables. ``ocx add`` rejects
   duplicates only within the *same* group. ``ocx remove`` gains ``--group``
   to disambiguate when the same name appears in multiple groups.

2. **In-place project lock**: ``.ocx-lock`` sentinel file is deleted; ``ocx.toml``
   itself is the project mutex anchor. No ``.ocx-lock`` file must appear on disk
   after any project-mutating command.
"""
from __future__ import annotations

import json
import os
import subprocess
import tomllib
from pathlib import Path
from uuid import uuid4

import pytest

from src import conformance
from src.helpers import env_key, make_package
from src.runner import OcxRunner, PackageInfo, current_platform
from src.toolchain_fixtures import run_in

pytestmark = pytest.mark.command("add", "remove", "lock")

# ---------------------------------------------------------------------------
# Exit code constants — align with crates/ocx_lib/src/cli/exit_code.rs
# ---------------------------------------------------------------------------

EXIT_SUCCESS = 0
EXIT_USAGE = 64      # UsageError: BindingAlreadyExists, BindingAmbiguous, no ocx.toml


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _init_project(ocx: OcxRunner, project_dir: Path) -> None:
    """Create a minimal ``ocx.toml`` in ``project_dir`` via ``ocx init``."""
    result = run_in(ocx, project_dir, "init")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx init failed: rc={result.returncode}, stderr={result.stderr!r}"
    )


def _add_tool(
    ocx: OcxRunner,
    project_dir: Path,
    fq: str,
    group: str | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run ``ocx add [--group <group>] <fq>`` from ``project_dir``."""
    args = ["add"]
    if group is not None:
        args += ["--group", group]
    args.append(fq)
    return run_in(ocx, project_dir, *args)


def _remove_tool(
    ocx: OcxRunner,
    project_dir: Path,
    name: str,
    group: str | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run ``ocx remove [--group <group>] <name>`` from ``project_dir``."""
    args = ["remove"]
    if group is not None:
        args += ["--group", group]
    args.append(name)
    return run_in(ocx, project_dir, *args)


def _read_toml(project_dir: Path) -> str:
    return (project_dir / "ocx.toml").read_text()


# ---------------------------------------------------------------------------
# 1. Same binding name in default [tools] AND named [group.ci] succeeds
# ---------------------------------------------------------------------------


def test_add_same_name_default_and_named_group_succeeds(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx add cmake:1.0.0`` followed by ``ocx add --group ci cmake:1.0.0``
    must both succeed and leave ``cmake`` in both ``[tools]`` and
    ``[group.ci.tools]``.

    Per-group uniqueness contract: the same binding name may coexist in the
    default ``[tools]`` table and in any named ``[group.*]`` table.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_grp_both"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    binding = repo  # repo basename = binding key

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    # Add to default group.
    r1 = _add_tool(ocx, project_dir, pkg.fq)
    assert r1.returncode == EXIT_SUCCESS, (
        f"ocx add to default group failed: rc={r1.returncode}, stderr={r1.stderr!r}"
    )

    # Add same name to named group [group.ci.tools].
    r2 = _add_tool(ocx, project_dir, pkg.fq, group="ci")
    assert r2.returncode == EXIT_SUCCESS, (
        f"ocx add --group ci same name failed: rc={r2.returncode}, stderr={r2.stderr!r}"
    )

    toml = _read_toml(project_dir)
    # Binding must appear in the default [tools] section.
    assert binding in toml, (
        f"binding {binding!r} must be in ocx.toml after add to default; got:\n{toml}"
    )
    # The ci group section must also carry the binding, nested under `.tools`.
    assert "[group.ci.tools]" in toml, (
        f"[group.ci.tools] section must appear in ocx.toml after --group ci add; got:\n{toml}"
    )
    # Both occurrences must be present: at least 2 lines with the binding key.
    assert toml.count(binding) >= 2, (
        f"binding {binding!r} must appear in both [tools] and [group.ci.tools]; "
        f"got {toml.count(binding)} occurrences:\n{toml}"
    )


# ---------------------------------------------------------------------------
# 2. Same binding name in the same group is rejected
# ---------------------------------------------------------------------------


def test_add_same_name_same_group_is_a_noop(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Second ``ocx add cmake:1.0.0`` targeting the *same* default group
    is a no-op: exit 0, ``ocx.toml`` byte-identical, and the report names
    the binding as already added (#490). The 64 ``BindingAlreadyExists``
    refusal is reserved for a *different* identifier under an existing name.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_grp_dup"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    # First add must succeed.
    r1 = _add_tool(ocx, project_dir, pkg.fq)
    assert r1.returncode == EXIT_SUCCESS, (
        f"first ocx add failed: rc={r1.returncode}, stderr={r1.stderr!r}"
    )

    original_toml = _read_toml(project_dir)

    # Second add to the same (default) group is a no-op that reports itself.
    r2 = _add_tool(ocx, project_dir, pkg.fq)
    assert r2.returncode == EXIT_SUCCESS, (
        f"duplicate add to default group should be a no-op exit {EXIT_SUCCESS}; "
        f"rc={r2.returncode}, stderr={r2.stderr!r}"
    )
    combined = (r2.stderr + r2.stdout).lower()
    assert "already added" in combined, (
        f"the report must say the binding is already added; stderr:\n{r2.stderr}"
    )
    # ocx.toml must be unchanged.
    assert _read_toml(project_dir) == original_toml, (
        "ocx.toml must be byte-identical after a no-op duplicate add"
    )


# ---------------------------------------------------------------------------
# 3. --group targets only the named group on remove
# ---------------------------------------------------------------------------


def test_remove_with_group_targets_named_group(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx remove cmake --group ci`` removes the binding from ``[group.ci.tools]``
    but leaves ``cmake`` intact in the default ``[tools]`` table.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_grp_tgt"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    binding = repo

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    # Add to both default and ci group.
    r1 = _add_tool(ocx, project_dir, pkg.fq)
    assert r1.returncode == EXIT_SUCCESS, r1.stderr
    r2 = _add_tool(ocx, project_dir, pkg.fq, group="ci")
    assert r2.returncode == EXIT_SUCCESS, r2.stderr

    # Remove from ci only.
    r3 = _remove_tool(ocx, project_dir, binding, group="ci")
    assert r3.returncode == EXIT_SUCCESS, (
        f"ocx remove --group ci failed: rc={r3.returncode}, stderr={r3.stderr!r}"
    )

    toml = _read_toml(project_dir)

    # The binding must still exist in the default group (at least one occurrence).
    assert binding in toml, (
        f"binding {binding!r} must remain in [tools] after --group ci remove; "
        f"got:\n{toml}"
    )

    # After remove, there should be at most one occurrence of the binding key
    # (the one in [tools]); the ci entry must be gone.
    # We check that the ci group no longer holds the binding by verifying that
    # no line of the form `{binding} = "..."` appears in a [group.ci.tools] context.
    # Simplest proxy: the toml has binding appearing once, not twice.
    assert toml.count(f"{binding} =") == 1, (
        f"after --group ci remove, {binding!r} must appear exactly once "
        f"(in [tools] only); got {toml.count(f'{binding} =')} occurrences:\n{toml}"
    )


# ---------------------------------------------------------------------------
# 4. remove without --group when ambiguous errors
# ---------------------------------------------------------------------------


def test_remove_without_group_when_ambiguous_errors(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx remove cmake`` (no ``--group``) when ``cmake`` exists in both
    default and ``[group.ci.tools]`` must exit 64 (UsageError) and mention
    ``ambiguous`` plus both group names (``default``, ``ci``) in stderr.

    Error variant: ``BindingAmbiguous`` → ``UsageError`` (64).
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_grp_amb"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    binding = repo

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    r1 = _add_tool(ocx, project_dir, pkg.fq)
    assert r1.returncode == EXIT_SUCCESS, r1.stderr
    r2 = _add_tool(ocx, project_dir, pkg.fq, group="ci")
    assert r2.returncode == EXIT_SUCCESS, r2.stderr

    original_toml = _read_toml(project_dir)

    # Remove without --group on an ambiguous binding must fail.
    r3 = _remove_tool(ocx, project_dir, binding)
    assert r3.returncode == EXIT_USAGE, (
        f"ambiguous remove without --group should exit {EXIT_USAGE}; "
        f"rc={r3.returncode}, stderr={r3.stderr!r}"
    )

    combined = (r3.stderr + r3.stdout).lower()
    # The error message uses "multiple groups" / "disambiguate" to convey
    # ambiguity — accept either wording so the test is not brittle to
    # exact phrasing while still verifying the semantic content.
    assert "multiple groups" in combined or "ambiguous" in combined, (
        f"stderr must indicate the binding exists in multiple groups; stderr:\n{r3.stderr}"
    )
    assert "default" in combined, (
        f"stderr must name the 'default' group; stderr:\n{r3.stderr}"
    )
    assert "ci" in combined, (
        f"stderr must name the 'ci' group; stderr:\n{r3.stderr}"
    )

    # ocx.toml must be unchanged.
    assert _read_toml(project_dir) == original_toml, (
        "ocx.toml must be unchanged after an ambiguous remove error"
    )


# ---------------------------------------------------------------------------
# 5. remove without --group when unique succeeds
# ---------------------------------------------------------------------------


def test_remove_without_group_when_unique_succeeds(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx remove cmake`` (no ``--group``) when ``cmake`` exists only in
    ``[group.ci.tools]`` succeeds and removes it from that group.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_grp_uniq"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)
    binding = repo

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    # Add to ci group only (not to default).
    r1 = _add_tool(ocx, project_dir, pkg.fq, group="ci")
    assert r1.returncode == EXIT_SUCCESS, r1.stderr

    # Remove without --group; exactly one group contains it → should succeed.
    r2 = _remove_tool(ocx, project_dir, binding)
    assert r2.returncode == EXIT_SUCCESS, (
        f"remove without --group on unique binding failed: "
        f"rc={r2.returncode}, stderr={r2.stderr!r}"
    )

    toml = _read_toml(project_dir)
    assert f"{binding} =" not in toml, (
        f"binding {binding!r} must be gone from ocx.toml after remove; got:\n{toml}"
    )


# ---------------------------------------------------------------------------
# 6 + 7. No .ocx-lock sentinel after add / lock
# ---------------------------------------------------------------------------


def test_no_ocx_lock_sentinel_after_add(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """After ``ocx init`` + ``ocx add``, ``.ocx-lock`` must NOT exist in the
    project directory.

    The in-place lock scheme uses an exclusive ``flock(2)`` on ``ocx.toml``
    itself; no sentinel file should be written.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_nosentinel_add"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    r = _add_tool(ocx, project_dir, pkg.fq)
    assert r.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={r.returncode}, stderr={r.stderr!r}"
    )

    sentinel = project_dir / ".ocx-lock"
    assert not sentinel.exists(), (
        ".ocx-lock sentinel must NOT exist after ocx add; "
        "the in-place lock is held only during the mutation and released immediately"
    )


def test_no_ocx_lock_sentinel_after_lock(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """After ``ocx init`` + ``ocx add`` + ``ocx lock``, ``.ocx-lock`` must
    NOT exist in the project directory.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_nosentinel_lock"
    pkg = make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    r_add = _add_tool(ocx, project_dir, pkg.fq)
    assert r_add.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={r_add.returncode}, stderr={r_add.stderr!r}"
    )

    r_lock = subprocess.run(
        [str(ocx.binary), "lock"],
        cwd=project_dir,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    assert r_lock.returncode == EXIT_SUCCESS, (
        f"ocx lock failed: rc={r_lock.returncode}, stderr={r_lock.stderr!r}"
    )

    sentinel = project_dir / ".ocx-lock"
    assert not sentinel.exists(), (
        ".ocx-lock sentinel must NOT exist after ocx lock; "
        "the in-place lock is held only during the resolve cycle and released immediately"
    )


# ---------------------------------------------------------------------------
# { from = "default" } group bindings
# ---------------------------------------------------------------------------

EXIT_CONFIG = 78
EXIT_DATA = 65  # stale ocx.lock
EXIT_STALE = 88  # `lock --check`


def test_group_from_without_a_default_entry_is_a_config_error(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A dangling ``{ from = "default" }`` exits 78 and names the group and tool."""
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        '[group.lint.tools]\nuv = { from = "default" }\n'
    )

    result = run_in(ocx, project, "lock")

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert "lint" in result.stderr and "uv" in result.stderr, result.stderr


def test_group_from_other_than_default_is_a_config_error(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Only ``"default"`` is a valid ``from`` source."""
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        '[tools]\nuv = "ocx.sh/uv:0.9.3"\n\n[group.lint.tools]\nuv = { from = "ci" }\n'
    )

    result = run_in(ocx, project, "lock")

    assert result.returncode == EXIT_CONFIG, result.stderr


def test_switching_to_from_default_drops_the_group_pin(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A group binding locked on its own, then changed to ``{ from = "default" }``, takes the
    default pin on the next ``ocx lock``; a group that stays literal keeps its own."""
    repo = f"t_{uuid4().hex[:8]}_from_switch"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=True)
    project = tmp_path / "proj"
    project.mkdir()
    ref = f'"{ocx.registry}/{repo}:latest"'
    default = f"[tools]\nuv = {ref}\n"

    def lock(text: str) -> dict[str, list[str]]:
        (project / "ocx.toml").write_text(text)
        result = run_in(ocx, project, "lock", "--no-pull")
        assert result.returncode == EXIT_SUCCESS, result.stderr
        tools = tomllib.loads((project / "ocx.lock").read_text())["tool"]
        return {t["group"]: sorted(t["platforms"].values()) for t in tools}

    lock(default)
    make_package(ocx, repo, "2.0.0", tmp_path, cascade=True)
    ci = f"\n[group.ci.tools]\nuv = {ref}\n"
    before = lock(f"{default}\n[group.lint.tools]\nuv = {ref}\n{ci}")
    assert before["lint"] != before["default"], "the setup needs two pins of one tag"

    switched = f'{default}\n[group.lint.tools]\nuv = {{ from = "default" }}\n{ci}'
    (project / "ocx.toml").write_text(switched)
    check = run_in(ocx, project, "lock", "--check")
    assert check.returncode == EXIT_STALE, check.stderr
    # `upgrade` has nothing to move here and still refuses, naming the group tool.
    for args in (("exec", "--", "true"), ("pull",), ("upgrade", "--check"), ("upgrade",)):
        result = run_in(ocx, project, *args)
        assert result.returncode == EXIT_DATA, f"{args}: {result.returncode}\n{result.stderr}"
    assert "binding 'uv' in group 'lint' follows [tools]" in result.stderr, result.stderr
    assert "run `ocx lock`" in result.stderr, result.stderr

    after = lock(switched)
    assert run_in(ocx, project, "lock", "--check").returncode == EXIT_SUCCESS

    assert after["default"] == before["default"], "the default pin must not move"
    assert after["lint"] == after["default"], "the follower must take the default pin"
    assert after["ci"] == before["ci"], "a literal binding keeps its own pin"


def test_add_to_named_group_pulls_the_package(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx add -g lint <pkg>`` materialises the package, not only the default group.

    Regression: the default-group-only pull left a package added to a named group
    declared and locked but absent from the object store.
    """
    pkg = make_package(ocx, f"t_{uuid4().hex[:8]}_grp_pull", "1.0.0", tmp_path, cascade=False)
    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    _init_project(ocx, project_dir)

    added = _add_tool(ocx, project_dir, pkg.fq, group="lint")
    assert added.returncode == EXIT_SUCCESS, f"rc={added.returncode}, stderr={added.stderr!r}"

    located = run_in(ocx, project_dir, "package", "which", pkg.fq)
    assert located.returncode == EXIT_SUCCESS, (
        f"a package added with -g lint must be in the store; which rc={located.returncode}, "
        f"stderr={located.stderr!r}"
    )


def test_add_to_named_group_downloads_only_the_added_package(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx add -g lint pkg`` stores pkg and nothing else in lint (or any group)."""
    other = make_package(ocx, f"t_{uuid4().hex[:8]}_grp_other", "1.0.0", tmp_path, cascade=False)
    added = make_package(ocx, f"t_{uuid4().hex[:8]}_grp_added", "1.0.0", tmp_path, cascade=False)
    project_dir = tmp_path / "proj"
    project_dir.mkdir()
    (project_dir / "ocx.toml").write_text(f'[group.lint.tools]\nother = "{other.fq}"\n')
    assert run_in(ocx, project_dir, "lock", "--no-pull").returncode == EXIT_SUCCESS

    result = _add_tool(ocx, project_dir, added.fq, group="lint")
    assert result.returncode == EXIT_SUCCESS, result.stderr

    assert run_in(ocx, project_dir, "package", "which", added.fq).returncode == EXIT_SUCCESS
    assert run_in(ocx, project_dir, "package", "which", other.fq).returncode != EXIT_SUCCESS, (
        "a pin `add` did not change must not be downloaded"
    )


# ---------------------------------------------------------------------------
# `platforms` on a tool: skipped on every platform the list does not admit
# ---------------------------------------------------------------------------

EXIT_NOT_FOUND_COMMAND = 65


def _foreign() -> tuple[str, str]:
    """A platform whose OS is never the host's, and its ``platforms`` value."""
    if current_platform().startswith("windows/"):
        return "linux/amd64", "linux"
    return "windows/amd64", "windows"


def _ocx(ocx: OcxRunner, project: Path, *args: str) -> subprocess.CompletedProcess[str]:
    result = run_in(ocx, project, *args)
    if "json" in args:
        conformance.observe(args, result.stdout, result.returncode)
    return result


def _ok(ocx: OcxRunner, project: Path, *args: str) -> subprocess.CompletedProcess[str]:
    result = _ocx(ocx, project, *args)
    assert result.returncode == EXIT_SUCCESS, f"{args}: rc={result.returncode}\n{result.stderr}{result.stdout}"
    return result


def _publish_tool(ocx: OcxRunner, tmp_path: Path, binary: str, platform: str | None = None) -> PackageInfo:
    """A package for ``platform`` only (default: the host) carrying the command ``binary``."""
    repo = f"t_{uuid4().hex[:8]}_{binary}"
    return make_package(ocx, repo, "1.0.0", tmp_path, cascade=False, bins=[binary], platform=platform)


def _listed(pkg: PackageInfo, *values: str) -> str:
    return f'{{ package = "{pkg.fq}", platforms = {json.dumps(list(values))} }}'


def _write_locked(ocx: OcxRunner, tmp_path: Path, body: str) -> Path:
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(body)
    _ok(ocx, project, "lock", "--no-pull")
    return project


def _has_env(ocx: OcxRunner, project: Path, pkg: PackageInfo, *args: str) -> bool:
    """Whether ``ocx env`` composes ``pkg``, seen through its ``<REPO>_HOME`` variable."""
    items = json.loads(_ok(ocx, project, "--format", "json", "env", *args).stdout)["items"]
    return f"{env_key(pkg.repo)}_HOME" in {item["key"] for item in items}


def _assert_error(result: subprocess.CompletedProcess[str], code: int, slug: str) -> str:
    """Exit code and ``error.detail`` of a ``--format json`` run; returns all of its output."""
    assert result.returncode == code, f"rc={result.returncode}\n{result.stderr}{result.stdout}"
    assert json.loads(result.stdout)["error"]["detail"] == slug, result.stdout
    return result.stdout + result.stderr


def _two_tool_project(
    ocx: OcxRunner, tmp_path: Path, *, host_build: bool = False
) -> tuple[Path, PackageInfo, PackageInfo]:
    """``hosttool`` for the host, and ``foreigntool`` listed for a platform that is not the host's."""
    platform, value = _foreign()
    host = _publish_tool(ocx, tmp_path, "hostbin")
    foreign = _publish_tool(ocx, tmp_path, "foreignbin", None if host_build else platform)
    project = _write_locked(
        ocx, tmp_path, f'[tools]\nhosttool = "{host.fq}"\nforeigntool = {_listed(foreign, value)}\n'
    )
    return project, host, foreign


@pytest.mark.parametrize("host_build", [False, True], ids=["no-host-build", "host-build"])
def test_pull_skips_a_tool_listed_for_another_platform(ocx: OcxRunner, tmp_path: Path, host_build: bool) -> None:
    """The list alone decides: the tool is skipped even when a build for the host exists."""
    project, host, foreign = _two_tool_project(ocx, tmp_path, host_build=host_build)

    pulled = _ok(ocx, project, "pull")

    assert "foreigntool" in pulled.stderr and current_platform() in pulled.stderr, pulled.stderr
    assert _has_env(ocx, project, host)
    assert not _has_env(ocx, project, foreign)
    _ok(ocx, project, "exec", "--", "hostbin")


def test_a_tool_without_a_list_and_without_a_host_build_still_fails(ocx: OcxRunner, tmp_path: Path) -> None:
    foreign = _publish_tool(ocx, tmp_path, "foreignbin", _foreign()[0])
    project = _write_locked(ocx, tmp_path, f'[tools]\nforeigntool = "{foreign.fq}"\n')

    result = _ocx(ocx, project, "--format", "json", "pull")

    _assert_error(result, EXIT_CONFIG, "no_host_platform_manifest")


def test_a_listed_host_without_a_build_still_fails(ocx: OcxRunner, tmp_path: Path) -> None:
    foreign = _publish_tool(ocx, tmp_path, "foreignbin", _foreign()[0])
    host_os = current_platform().split("/")[0]
    project = _write_locked(ocx, tmp_path, f"[tools]\nforeigntool = {_listed(foreign, host_os)}\n")

    result = _ocx(ocx, project, "--format", "json", "pull")

    _assert_error(result, EXIT_CONFIG, "no_host_platform_manifest")


@pytest.mark.parametrize(
    "command",
    [
        ["exec", "foreigntool", "--", "foreignbin"],
        ["pull", "foreigntool"],
        ["inspect", "--resolve", "foreigntool"],
        ["vendor", "-o", "vendored", "foreigntool"],
    ],
    ids=["exec", "pull", "inspect", "vendor"],
)
def test_asking_for_a_skipped_tool_by_name_is_refused(ocx: OcxRunner, tmp_path: Path, command: list[str]) -> None:
    project, _, _ = _two_tool_project(ocx, tmp_path)

    result = _ocx(ocx, project, "--format", "json", *command)

    output = _assert_error(result, EXIT_CONFIG, "tool_skipped_on_platform")
    assert "foreigntool" in output and current_platform() in output and "ocx.toml" in output, output


@pytest.mark.parametrize(
    "command",
    [
        ["env", "--shell=bash"],
        ["direnv", "export"],
        ["self", "activate", "--reconcile", "--shell=bash"],
        ["inspect", "--resolve"],
        ["inspect", "--closure"],
    ],
    ids=["env", "direnv", "hook", "inspect-resolve", "inspect-closure"],
)
def test_the_list_leaves_the_tool_out(ocx: OcxRunner, tmp_path: Path, command: list[str]) -> None:
    """A host build exists, so only the list can leave the tool out."""
    project, host, foreign = _two_tool_project(ocx, tmp_path, host_build=True)
    _ok(ocx, project, "pull")

    output = _ok(ocx, project, *command).stdout

    assert host.repo in output or env_key(host.repo) in output, output
    assert foreign.repo not in output and env_key(foreign.repo) not in output, output


@pytest.mark.parametrize("command", [["env"], ["env", "--shell=bash"]], ids=["report", "shell"])
def test_the_global_environment_leaves_the_tool_out(ocx: OcxRunner, tmp_path: Path, command: list[str]) -> None:
    project, host, foreign = _two_tool_project(ocx, tmp_path, host_build=True)
    (Path(ocx.env["OCX_HOME"]) / "ocx.toml").write_text((project / "ocx.toml").read_text())
    _ok(ocx, tmp_path, "--global", "lock")
    # The global tier shows installed tools only, so without this it would omit the tool for that reason.
    _ok(ocx, tmp_path, "package", "pull", foreign.fq)

    output = _ok(ocx, tmp_path, "--global", *command).stdout

    assert env_key(host.repo) in output, output
    assert env_key(foreign.repo) not in output, output


def test_a_skipped_tool_does_not_make_the_rendered_toolchain_look_stale(ocx: OcxRunner, tmp_path: Path) -> None:
    """In ``bin`` mode the prompt hook compares the links with the lock before it emits ``active/bin``."""
    project, _, foreign = _two_tool_project(ocx, tmp_path, host_build=True)
    toml = project / "ocx.toml"
    toml.write_text(f'activate = "bin"\n\n{toml.read_text()}')
    _ok(ocx, project, "pull")
    _ok(ocx, project, "package", "pull", foreign.fq)

    output = _ok(ocx, project, "self", "activate", "--reconcile", "--shell=bash").stdout

    assert "active/bin" in output.replace("\\", "/"), output
    assert "has not been rendered" not in output, output
    assert not os.path.lexists(project / ".ocx" / "toolchain" / "links" / "default" / "foreigntool")


def test_a_list_added_later_removes_the_link_and_the_launcher(ocx: OcxRunner, tmp_path: Path) -> None:
    tool = _publish_tool(ocx, tmp_path, "laterbin")
    project = _write_locked(ocx, tmp_path, f'[tools]\nlatertool = "{tool.fq}"\n')
    _ok(ocx, project, "pull")
    home = project / ".ocx" / "toolchain"
    link = home / "links" / "default" / "latertool"

    def launchers() -> list[str]:
        return [entry.name for entry in (home / "active" / "bin").iterdir() if entry.name.startswith("laterbin")]

    assert link.exists() and launchers(), "precondition: the first pull renders both"
    (project / "ocx.toml").write_text(f"[tools]\nlatertool = {_listed(tool, _foreign()[1])}\n")
    _ok(ocx, project, "lock")
    _ok(ocx, project, "pull")

    assert not os.path.lexists(link)
    assert not launchers()


def test_with_replaces_a_skipped_tool_asked_for_by_name(ocx: OcxRunner, tmp_path: Path) -> None:
    project, host, foreign = _two_tool_project(ocx, tmp_path, host_build=True)
    named = ("exec", "--with", foreign.fq, "foreigntool", "--")

    _ok(ocx, project, *named, "foreignbin")
    child = _ok(ocx, project, *named, "env").stdout

    assert env_key(foreign.repo) in child, child
    assert env_key(host.repo) not in child, "naming one tool must not compose the others"


def test_the_refusal_names_the_lists_of_every_selected_group(ocx: OcxRunner, tmp_path: Path) -> None:
    others = [name for name in ("windows", "darwin", "linux") if name != current_platform().split("/")[0]]
    pkg = _publish_tool(ocx, tmp_path, "sharedbin")
    project = _write_locked(
        ocx,
        tmp_path,
        f"[tools]\nshared = {_listed(pkg, others[0])}\n\n[group.ci.tools]\nshared = {_listed(pkg, others[1])}\n",
    )

    result = _ocx(ocx, project, "--format", "json", "exec", "-g", "default,ci", "shared", "--", "sharedbin")

    output = _assert_error(result, EXIT_CONFIG, "tool_skipped_on_platform")
    assert f"{others[0]}, {others[1]}" in output, output


@pytest.mark.parametrize("command", [["exec", "nosuch", "--", "hostbin"], ["pull", "nosuch"]], ids=["exec", "pull"])
def test_an_unknown_tool_name_stays_a_usage_error(ocx: OcxRunner, tmp_path: Path, command: list[str]) -> None:
    host = _publish_tool(ocx, tmp_path, "hostbin")
    project = _write_locked(ocx, tmp_path, f'[tools]\nhosttool = "{host.fq}"\n')

    result = _ocx(ocx, project, *command)

    assert result.returncode == EXIT_USAGE, f"rc={result.returncode}\n{result.stderr}"


def test_a_command_that_is_not_found_names_the_skipped_tool(ocx: OcxRunner, tmp_path: Path) -> None:
    project, _, _ = _two_tool_project(ocx, tmp_path)

    result = _ocx(ocx, project, "--format", "json", "exec", "--", "foreignbin")

    output = _assert_error(result, EXIT_NOT_FOUND_COMMAND, "command_not_found")
    assert "foreigntool" in output, output


@pytest.mark.parametrize("locked", [True, False], ids=["locked", "no-lock"])
def test_status_marks_a_skipped_tool(ocx: OcxRunner, tmp_path: Path, locked: bool) -> None:
    project, _, _ = _two_tool_project(ocx, tmp_path)
    if not locked:
        (project / "ocx.lock").unlink()

    report = json.loads(_ok(ocx, project, "--format", "json", "status").stdout)
    plain = _ok(ocx, project, "status").stdout

    tools = report["groups"]["default"]["tools"]
    assert tools["foreigntool"]["skipped"] is True
    assert tools["hosttool"]["skipped"] is False
    marked = [line for line in plain.splitlines() if "skipped on this platform" in line]
    assert len(marked) == 1 and "foreigntool" in marked[0], plain


def test_a_list_in_a_group_skips_the_tool(ocx: OcxRunner, tmp_path: Path) -> None:
    platform, value = _foreign()
    foreign = _publish_tool(ocx, tmp_path, "foreignbin", platform)
    project = _write_locked(ocx, tmp_path, f"[group.ci.tools]\nforeigntool = {_listed(foreign, value)}\n")

    pulled = _ok(ocx, project, "pull", "-g", "ci")

    assert "foreigntool" in pulled.stderr, pulled.stderr
    assert not _has_env(ocx, project, foreign, "-g", "ci")


def test_a_from_entry_takes_over_the_list(ocx: OcxRunner, tmp_path: Path) -> None:
    platform, value = _foreign()
    foreign = _publish_tool(ocx, tmp_path, "foreignbin", platform)
    project = _write_locked(
        ocx,
        tmp_path,
        f"[tools]\nforeigntool = {_listed(foreign, value)}\n"
        '\n[group.ci.tools]\nforeigntool = { from = "default" }\n',
    )

    _ok(ocx, project, "pull", "-g", "ci")
    report = json.loads(_ok(ocx, project, "--format", "json", "status").stdout)

    assert not _has_env(ocx, project, foreign, "-g", "ci")
    assert report["groups"]["ci"]["tools"]["foreigntool"]["skipped"] is True


def test_one_selected_group_that_needs_the_tool_is_enough(ocx: OcxRunner, tmp_path: Path) -> None:
    value = _foreign()[1]
    pkg = _publish_tool(ocx, tmp_path, "sharedbin")
    project = _write_locked(
        ocx, tmp_path, f'[tools]\nshared = {_listed(pkg, value)}\n\n[group.ci.tools]\nshared = "{pkg.fq}"\n'
    )

    assert not _has_env(ocx, project, pkg)
    assert _has_env(ocx, project, pkg, "-g", "default", "-g", "ci")
    _ok(ocx, project, "exec", "-g", "default", "-g", "ci", "--", "sharedbin")


def test_platforms_beside_from_is_a_config_error(ocx: OcxRunner, tmp_path: Path) -> None:
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        '[tools]\nuv = "ocx.sh/uv:0.9.3"\n\n[group.lint.tools]\nuv = { from = "default", platforms = ["linux"] }\n'
    )

    result = _ocx(ocx, project, "lock")

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert "lint" in result.stderr and "uv" in result.stderr, result.stderr


@pytest.mark.parametrize(("libc", "used"), [("libc.musl", False), ("libc.glibc", True)])
def test_a_libc_in_the_list_is_compared_with_the_target(
    ocx: OcxRunner, tmp_path: Path, libc: str, used: bool
) -> None:
    pkg = _publish_tool(ocx, tmp_path, "libcbin", "linux/amd64")
    project = _write_locked(ocx, tmp_path, f"[tools]\nlibctool = {_listed(pkg, 'linux+libc.glibc')}\n")

    assert _has_env(ocx, project, pkg, "-p", f"linux/amd64+{libc}") is used


@pytest.mark.parametrize(
    ("key", "value", "hint"),
    [
        ("platforms", ["macos"], "darwin"),
        ("platforms", ["linux/x86_64"], "amd64"),
        ("platforms", [], "exampletool"),
        ("required-platforms", ["linux"], "linux/"),
        ("required-platforms", [], "remove"),
    ],
    ids=["macos", "x86_64", "empty-list", "required-without-arch", "required-empty"],
)
def test_a_bad_platform_value_is_a_config_error_with_a_hint(
    ocx: OcxRunner, tmp_path: Path, key: str, value: list[str], hint: str
) -> None:
    """Parsing refuses the value, so no package has to exist."""
    if key == "platforms":
        body = f'[tools]\nexampletool = {{ package = "ocx.sh/example:1", platforms = {json.dumps(value)} }}\n'
    else:
        body = f'{key} = {json.dumps(value)}\n\n[tools]\nexampletool = "ocx.sh/example:1"\n'
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(body)

    result = _ocx(ocx, project, "lock")

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert hint in result.stderr, result.stderr
    # Not the generic refusal of a key or a shape the parser does not know.
    for generic in ("unknown field", "untagged enum", "invalid type"):
        assert generic not in result.stderr, result.stderr


def _all_skipped_project(ocx: OcxRunner, tmp_path: Path) -> Path:
    pkg = _publish_tool(ocx, tmp_path, "foreignbin")
    return _write_locked(ocx, tmp_path, f"[tools]\nforeigntool = {_listed(pkg, _foreign()[1])}\n")


def test_export_import_and_vendor_succeed_with_every_tool_skipped(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _all_skipped_project(ocx, tmp_path)
    exported_dir = tmp_path / "export"
    vendored_dir = tmp_path / "vendor"

    exported = _ok(ocx, project, "--format", "json", "export", "-p", current_platform(), "-o", str(exported_dir))
    imported = _ok(ocx, project, "--format", "json", "import", str(exported_dir))
    _ok(ocx, project, "vendor", "-o", str(vendored_dir))

    assert json.loads(exported.stdout)["packages"] == []
    assert json.loads(imported.stdout)["items"] == []
    assert json.loads((vendored_dir / "manifest.json").read_text())["vendor"]["packages"] == []


def test_export_of_a_selection_that_names_nothing_stays_a_usage_error(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _write_locked(ocx, tmp_path, "[tools]\n")

    result = _ocx(ocx, project, "export", "-p", current_platform(), "-o", str(tmp_path / "export"))

    assert result.returncode == EXIT_USAGE, f"rc={result.returncode}\n{result.stderr}"
