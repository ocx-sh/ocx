# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for ``ocx lock`` (plan Phase 3).

These tests trace one-to-one to the 11 acceptance-test bullets at plan
lines 614–625.  They exercise the full CLI boundary against the fixture
Docker-compose registry: ``ocx lock`` walks CWD for ``ocx.toml``,
resolves every tool's advisory tag to an OCI index-manifest digest, and
writes a deterministic ``ocx.lock`` next to the config.

Specification mode (contract-first TDD)
---------------------------------------
All tests below run against the current Phase 3 *stub*.  ``ocx lock``
calls ``unimplemented!()`` in both the CLI command (``command/lock.rs``)
and the resolver (``project/resolve.rs::resolve_lock``).  Every test in
this file is therefore expected to FAIL against the stub — the contract
they encode is the Phase 3 implementation target.

F3 compliance: classification is asserted via **exit codes** (stable,
sysexits-aligned) and **file side effects** (written / not written).
No test asserts on not-yet-existing ``ProjectErrorKind`` variants.

Gitattributes coverage (test 11) is the ONLY Python-only coverage point
for the note — the unit-test counterpart is tombstoned in
``crates/ocx_project/src/resolve.rs`` (see docstring there).
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path
from uuid import uuid4

import pytest

from src import conformance
from src.assertions import assert_not_exists
from src.helpers import make_package, write_ocx_toml
from src.registry import fetch_manifest_digest, fetch_manifest_raw, put_manifest
from src.runner import OcxRunner, PackageInfo, current_platform, registry_dir
from src.toolchain_fixtures import packages_present_count, run_in

pytestmark = pytest.mark.command("lock")

# ---------------------------------------------------------------------------
# Exit code constants — align with crates/ocx_lib/src/cli/exit_code.rs
# ---------------------------------------------------------------------------

EXIT_SUCCESS = 0
EXIT_USAGE = 64       # no ocx.toml / dropped flag (--group, -g, --upgrade)
EXIT_DATA = 65        # stale ocx.lock
EXIT_UNAVAILABLE = 69
EXIT_CONFIG = 78      # corrupt ocx.lock
EXIT_NOT_FOUND = 79   # tag unresolvable


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _ocx_cmd(ocx: OcxRunner, *args: str) -> list[str]:
    """Build an argv list for ``ocx`` with the runner's isolated env."""
    return [str(ocx.binary), *args]


def _run_lock_with_project(
    ocx: OcxRunner,
    cwd: Path,
    project_path: Path,
    *extra: str,
) -> subprocess.CompletedProcess[str]:
    """Run ``ocx --project <project_path> lock`` from ``cwd``.

    Passes the ``--project`` global flag before the ``lock`` subcommand so
    the resolver uses the explicit config rather than the CWD-walk result.
    """
    cmd = [str(ocx.binary), "--project", str(project_path), "lock", *extra]
    return subprocess.run(
        cmd,
        cwd=cwd,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )


def _two_pushed_tools(
    ocx: OcxRunner,
    tmp_path: Path,
) -> tuple[str, str, str, str]:
    """Publish two distinct tool packages (each with one tag) and return
    their ``(registry/repo:tag)`` identifier strings along with the
    fully-qualified tool binding values to write into ``ocx.toml``.

    Returns ``(repo_a, tag_a, repo_b, tag_b)``. Callers interpolate
    ``{ocx.registry}/{repo}:{tag}`` as the TOML value — always the full
    form because Phase 2 requires ``registry/repo:tag`` in ``ocx.toml``.
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_tool_a"
    repo_b = f"t_{short}_tool_b"
    tag_a = "1.0.0"
    tag_b = "2.0.0"
    make_package(ocx, repo_a, tag_a, tmp_path, cascade=False)
    make_package(ocx, repo_b, tag_b, tmp_path, cascade=False)
    return repo_a, tag_a, repo_b, tag_b


def _read_lock_text(project_dir: Path) -> str:
    return (project_dir / "ocx.lock").read_text()


def _read_lock_bytes(project_dir: Path) -> bytes:
    return (project_dir / "ocx.lock").read_bytes()


# V2 lock shape: each ``[[tool]]`` carries a bare ``repository`` coordinate
# (no tag, no digest) and a ``[tool.platforms]`` table mapping a lossless
# platform key to a per-platform leaf digest. The outer image-index digest is
# NOT stored (ADR per-platform leaf pinning). There is no ``pinned`` line.
_REPOSITORY_RE = re.compile(r'repository\s*=\s*"([^"@:]+(?::\d+)?/[^"@:]+)"')
_LEAF_RE = re.compile(r'"[^"]+"\s*=\s*"sha256:([0-9a-f]{64})"')


def _repository_values(lock_text: str) -> list[str]:
    """Return ``[registry/repo, ...]`` for every locked tool's ``repository``."""
    return _REPOSITORY_RE.findall(lock_text)


def _leaf_digests(lock_text: str) -> list[str]:
    """Return every per-platform leaf digest hex recorded under
    ``[tool.platforms]``."""
    return _LEAF_RE.findall(lock_text)


def _tool_leaf_digests(lock_text: str, name: str) -> list[str]:
    """Return the sorted per-platform leaf digests for the ``[[tool]]`` entry
    whose ``name`` is ``name``.

    Slices from the tool's ``name = "<name>"`` line to the next ``[[tool]]``
    boundary (or end of file) and collects every leaf digest in that tool's
    ``[tool.platforms]`` table. A lock entry has no single ``pinned`` digest —
    "did this tool's content change?" is answered by its leaf set.
    """
    start = lock_text.index(f'name = "{name}"')
    rest = lock_text[start:]
    next_tool = rest.find("[[tool]]", len("[[tool]]"))
    slice_text = rest if next_tool == -1 else rest[:next_tool]
    return sorted(_LEAF_RE.findall(slice_text))


# ---------------------------------------------------------------------------
# 1. Happy path — two tools → well-shaped lock
# ---------------------------------------------------------------------------


@pytest.mark.smoke
def test_lock_two_tools_produces_valid_lock_file(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` against a fixture registry with two tools → produces
    a correctly shaped V4 ``ocx.lock`` (``[[tool]]`` entries with a bare
    ``repository`` + ``[tool.platforms]`` leaf map, sorted by ``(group,
    name)``, valid declaration hash, ``lock_version = 4``).
    """
    repo_a, tag_a, repo_b, tag_b = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
beta = "{ocx.registry}/{repo_b}:{tag_b}"
""",
    )

    result = run_in(ocx, project, "lock")

    assert result.returncode == EXIT_SUCCESS, (
        f"ocx lock failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert (project / "ocx.lock").is_file(), "ocx.lock was not written"

    lock_text = _read_lock_text(project)

    # Metadata header: required fields present. The writer only emits V3.
    assert "lock_version = 4" in lock_text, "lock_version = 4 missing"
    assert "declaration_hash_version = 1" in lock_text, (
        "declaration_hash_version = 1 missing"
    )
    assert re.search(r'declaration_hash\s*=\s*"sha256:[0-9a-f]{64}"', lock_text), (
        "declaration_hash must be sha256:<64-hex>"
    )
    assert re.search(r'generated_by\s*=\s*"ocx\s+[^"]+"', lock_text), (
        "generated_by must be 'ocx <version>'"
    )
    assert re.search(r'generated_at\s*=\s*"[0-9T:\-+.Z]+"', lock_text), (
        "generated_at must be an RFC3339 timestamp"
    )

    # Exactly two tool entries, sorted by (group, name) → alpha before beta.
    repositories = _repository_values(lock_text)
    assert len(repositories) == 2, f"expected 2 tool entries, got {len(repositories)}"
    alpha_idx = lock_text.index('name = "alpha"')
    beta_idx = lock_text.index('name = "beta"')
    assert alpha_idx < beta_idx, "entries must be sorted by (group, name)"

    # Each entry is the V2 shape: name, group, a BARE repository (no tag, no
    # digest), and a [tool.platforms] table with at least one leaf digest.
    for name, repo in [("alpha", repo_a), ("beta", repo_b)]:
        entry = re.search(
            r'\[\[tool\]\]\s*\n'
            rf'name\s*=\s*"{re.escape(name)}"\s*\n'
            r'group\s*=\s*"default"\s*\n'
            rf'repository\s*=\s*"{re.escape(ocx.registry + "/" + repo)}"\s*\n',
            lock_text,
        )
        assert entry is not None, (
            f"missing or malformed V2 [[tool]] entry for {name}; full lock:\n{lock_text}"
        )
        # The repository coordinate must be bare — no tag, no embedded digest.
        assert f'repository = "{ocx.registry}/{repo}@' not in lock_text, (
            f"repository for {name} must not carry a digest"
        )
        assert f'repository = "{ocx.registry}/{repo}:' not in lock_text, (
            f"repository for {name} must not carry a tag"
        )

    # The platforms map must carry at least one leaf digest per tool, and the
    # legacy ``pinned`` index-digest line must be absent everywhere.
    assert "[tool.platforms]" in lock_text, "lock must carry a [tool.platforms] table"
    assert len(_leaf_digests(lock_text)) >= 2, (
        f"expected at least one leaf digest per tool; full lock:\n{lock_text}"
    )
    assert "pinned =" not in lock_text, "lock must NOT carry a legacy `pinned` line"


# ---------------------------------------------------------------------------
# 2. Idempotent — byte-identical on rerun
# ---------------------------------------------------------------------------


def test_lock_json_report_names_each_binding_name(ocx: OcxRunner, tmp_path: Path) -> None:
    """The ``--format json`` report keys a locked binding by ``name`` at schema version 2."""
    repo_a, tag_a, _repo_b, _tag_b = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(project, f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
""")

    result = run_in(ocx, project, "--format", "json", "lock")

    assert result.returncode == EXIT_SUCCESS, result.stderr
    report = json.loads(result.stdout)
    assert report["schema_version"] == 2, report
    entry = report["items"][0]
    assert entry["name"] == "alpha", entry
    assert "binding" not in entry, entry


def test_lock_idempotent_byte_identical_on_rerun(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Second ``ocx lock`` run on unchanged ``ocx.toml`` → byte-identical
    output (``generated_at`` preserved via ``PinnedIdentifier::eq_content``).
    """
    repo_a, tag_a, repo_b, tag_b = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{repo_a}:{tag_a}"
b = "{ocx.registry}/{repo_b}:{tag_b}"
""",
    )

    first = run_in(ocx, project, "lock")
    assert first.returncode == EXIT_SUCCESS, (
        f"first lock failed: rc={first.returncode}\nstderr:\n{first.stderr}"
    )
    first_bytes = _read_lock_bytes(project)

    second = run_in(ocx, project, "lock")
    assert second.returncode == EXIT_SUCCESS, (
        f"second lock failed: rc={second.returncode}\nstderr:\n{second.stderr}"
    )
    second_bytes = _read_lock_bytes(project)

    assert first_bytes == second_bytes, (
        "ocx.lock must be byte-identical across idempotent runs"
    )


def test_lock_clean_does_not_bump_moved_tag(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` on a CLEAN lock (``ocx.toml`` byte-identical, its
    ``declaration_hash`` already matching the lock) leaves the pin UNCHANGED
    even when the upstream advisory tag has moved.

    A clean ``ocx lock`` is a reconcile, not a bump: it must carry the
    predecessor forward verbatim and produce a byte-identical lock. The
    lock-vs-update distinction is the whole point — advancing a moved tag on
    a clean lock collapses ``ocx lock`` into ``ocx update``. Use ``ocx
    update`` to force-advance.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_clean_noop"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=True)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
mover = "{ocx.registry}/{repo}:latest"
""",
    )

    initial = run_in(ocx, project, "lock")
    assert initial.returncode == EXIT_SUCCESS, initial.stderr
    initial_bytes = _read_lock_bytes(project)
    initial_leaves = _tool_leaf_digests(_read_lock_text(project), "mover")
    assert initial_leaves, "mover must record leaf digests"

    # Advance the moving tag upstream (cascade re-points ``:latest``). The
    # ``ocx.toml`` text is unchanged, so the lock is still CLEAN (its stored
    # declaration_hash still matches the config).
    make_package(ocx, repo, "2.0.0", tmp_path, cascade=True)
    refresh = subprocess.run(
        _ocx_cmd(ocx, "index", "update", f"{ocx.registry}/{repo}"),
        cwd=project,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    assert refresh.returncode == EXIT_SUCCESS, refresh.stderr

    # Clean reconcile: bare `ocx lock` must NOT bump the moved tag.
    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_SUCCESS, (
        f"clean ocx lock failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    after_bytes = _read_lock_bytes(project)
    after_leaves = _tool_leaf_digests(_read_lock_text(project), "mover")
    assert after_leaves == initial_leaves, (
        "a clean ocx lock must NOT re-resolve the moved tag (pin preserved); "
        "use `ocx update` to force-advance"
    )
    assert after_bytes == initial_bytes, (
        "a clean ocx lock must produce a byte-identical lock (idempotent no-op)"
    )


def test_lock_dirty_keeps_the_pins_of_unchanged_bindings(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` on a DIRTY lock (``ocx.toml`` changed since the last
    lock, so its ``declaration_hash`` no longer matches) re-resolves only the
    bindings whose declaration changed. Here a second tool is appended to
    ``ocx.toml`` between the two lock runs: the new tool is locked and the
    pre-existing tool keeps its pin although its moving tag advanced.
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_dirty_a"
    repo_b = f"t_{short}_dirty_b"
    # `a` cascades so its `:latest` is a real moving tag we can advance.
    make_package(ocx, repo_a, "1.0.0", tmp_path, cascade=True)
    make_package(ocx, repo_b, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{repo_a}:latest"
""",
    )

    initial = run_in(ocx, project, "lock")
    assert initial.returncode == EXIT_SUCCESS, initial.stderr
    initial_a = _tool_leaf_digests(_read_lock_text(project), "a")
    assert initial_a, "tool 'a' must record leaf digests"

    # Advance `a`'s moving tag upstream, AND change `ocx.toml` by appending a
    # second tool. The config change makes the lock DIRTY (declaration_hash
    # mismatch), but `a`'s declaration is untouched, so its pin carries forward.
    make_package(ocx, repo_a, "2.0.0", tmp_path, cascade=True)
    for repo in (repo_a, repo_b):
        refresh = subprocess.run(
            _ocx_cmd(ocx, "index", "update", f"{ocx.registry}/{repo}"),
            cwd=project,
            capture_output=True,
            text=True,
            env=ocx.env, check=False,
        )
        assert refresh.returncode == EXIT_SUCCESS, refresh.stderr
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{repo_a}:latest"
b = "{ocx.registry}/{repo_b}:1.0.0"
""",
    )

    # Bare `ocx lock` locks the new tool `b` and leaves `a` where it was.
    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_SUCCESS, (
        f"dirty ocx lock failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    after_a = _tool_leaf_digests(_read_lock_text(project), "a")
    after_b = _tool_leaf_digests(_read_lock_text(project), "b")
    assert after_a == initial_a, (
        "ocx lock must carry forward 'a': its declaration did not change, "
        "so its moved tag is `ocx update`'s job"
    )
    assert after_b, "the newly declared tool 'b' must be locked"


def test_lock_reresolves_an_entry_naming_another_repository(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A lock entry hand-edited to another repository under an unchanged
    ``declaration_hash`` is not current, so ``ocx lock`` re-resolves it
    instead of refusing: every other command names ``ocx lock`` as the fix.
    """
    short = uuid4().hex[:8]
    declared = f"t_{short}_declared"
    other = f"t_{short}_other"
    make_package(ocx, declared, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, other, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{declared}:1.0.0"
""",
    )
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS

    lock_path = project / "ocx.lock"
    locked = f'repository = "{ocx.registry}/{declared}"'
    lock_text = lock_path.read_text()
    assert locked in lock_text, lock_text
    lock_path.write_text(lock_text.replace(locked, f'repository = "{ocx.registry}/{other}"'))

    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx lock must repair the entry; rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert locked in _read_lock_text(project), "the entry names the declared repository again"


def test_lock_entry_with_an_older_declared_tag_is_not_current(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A merge that keeps the new ``declaration_hash`` and an old tool entry
    leaves a stale lock: ``lock --check`` exits 88, ``exec``, ``pull`` and
    ``upgrade`` exit 65, ``upgrade`` names both spellings, and ``ocx lock``
    repairs it.
    """
    repo = f"t_{uuid4().hex[:8]}_retag"
    for tag in ("1.0.0", "2.0.0"):
        make_package(ocx, repo, tag, tmp_path, cascade=False)
    old_spelling = f"{ocx.registry}/{repo}:1.0.0"
    new_spelling = f"{ocx.registry}/{repo}:2.0.0"

    project = tmp_path / "proj"
    project.mkdir()
    lock_path = project / "ocx.lock"
    write_ocx_toml(project, f'[tools]\na = "{old_spelling}"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    old_lock = lock_path.read_text()
    write_ocx_toml(project, f'[tools]\na = "{new_spelling}"\n')
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS

    new_hash = re.search(r"^declaration_hash = .*$", lock_path.read_text(), re.MULTILINE)
    assert new_hash
    lock_path.write_text(re.sub(r"^declaration_hash = .*$", new_hash[0], old_lock, flags=re.MULTILINE))

    assert run_in(ocx, project, "lock", "--check").returncode == EXIT_STALE
    for args in (("exec", "--", "true"), ("pull",), ("upgrade", "--check")):
        result = run_in(ocx, project, *args)
        assert result.returncode == EXIT_DATA, f"{args}: {result.returncode}\n{result.stderr}"
    # `exec` and `pull` print the one stale-lock line; `upgrade` prints the drift.
    assert f"'{new_spelling}' in ocx.toml" in result.stderr, result.stderr
    assert f"ocx.lock records '{old_spelling}'" in result.stderr, result.stderr

    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert f'declared = "{new_spelling}"' in lock_path.read_text()
    assert run_in(ocx, project, "lock", "--check").returncode == EXIT_SUCCESS


def test_lock_written_by_ocx_is_current_for_every_spelling(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """No lock that ``ocx`` writes itself is refused, whatever the spelling."""
    repo = f"t_{uuid4().hex[:8]}_spell"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=True)
    full = f"{ocx.registry}/{repo}"
    digest = fetch_manifest_digest(ocx.registry, repo, "1.0.0")

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tagged = "{full}:1.0.0"
tagless = "{full}"
both = "{full}:1.0.0@{digest}"
digest = "{full}@{digest}"
listed = {{ package = "{full}:1.0.0", platforms = ["{current_platform()}"] }}

[group.ci.tools]
tagged = {{ from = "default" }}
""",
    )
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    assert run_in(ocx, project, "lock", "--check").returncode == EXIT_SUCCESS
    # A short form on the command line takes the default registry.
    added = run_in(ocx, project, "add", "--group", "short", f"{repo}:1.0.0")
    assert added.returncode == EXIT_SUCCESS, added.stderr
    result = run_in(ocx, project, "lock", "--check")
    assert result.returncode == EXIT_SUCCESS, result.stderr


# ---------------------------------------------------------------------------
# 3. Tag change rewrites only that entry
# ---------------------------------------------------------------------------


def test_lock_tag_change_rewrites_only_that_entry(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Change a tool's tag in ``ocx.toml``, re-run → only that tool's
    per-platform leaf digests change; ``generated_at`` and
    ``declaration_hash`` both update.
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_swap_a"
    repo_b = f"t_{short}_swap_b"

    # Tool 'a': two different tags (distinct digests).
    make_package(ocx, repo_a, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_a, "2.0.0", tmp_path, cascade=False)
    # Tool 'b': single tag, unchanging.
    make_package(ocx, repo_b, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{repo_a}:1.0.0"
b = "{ocx.registry}/{repo_b}:1.0.0"
""",
    )

    first = run_in(ocx, project, "lock")
    assert first.returncode == EXIT_SUCCESS, first.stderr
    first_text = _read_lock_text(project)
    first_hash = re.search(
        r'declaration_hash\s*=\s*"(sha256:[0-9a-f]{64})"', first_text
    ).group(1)
    first_generated_at = re.search(
        r'generated_at\s*=\s*"([^"]+)"', first_text
    ).group(1)
    first_leaves_a = _tool_leaf_digests(first_text, "a")
    first_leaves_b = _tool_leaf_digests(first_text, "b")
    assert first_leaves_a, "tool 'a' must record at least one leaf digest"
    assert first_leaves_b, "tool 'b' must record at least one leaf digest"

    # Swap 'a' tag 1.0.0 → 2.0.0.
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{repo_a}:2.0.0"
b = "{ocx.registry}/{repo_b}:1.0.0"
""",
    )
    second = run_in(ocx, project, "lock")
    assert second.returncode == EXIT_SUCCESS, second.stderr
    second_text = _read_lock_text(project)
    second_hash = re.search(
        r'declaration_hash\s*=\s*"(sha256:[0-9a-f]{64})"', second_text
    ).group(1)
    second_generated_at = re.search(
        r'generated_at\s*=\s*"([^"]+)"', second_text
    ).group(1)
    second_leaves_a = _tool_leaf_digests(second_text, "a")
    second_leaves_b = _tool_leaf_digests(second_text, "b")

    assert second_leaves_a != first_leaves_a, (
        "'a' leaf digests must change when its tag changes"
    )
    assert second_leaves_b == first_leaves_b, (
        "'b' leaf digests must be unchanged (its tag did not change)"
    )
    assert second_hash != first_hash, (
        "declaration_hash must update when ocx.toml changes"
    )
    assert second_generated_at != first_generated_at, (
        "generated_at must update when any tool's digest changes"
    )


# ---------------------------------------------------------------------------
# 4. Advisory tag change, same digest → generated_at preserved
# ---------------------------------------------------------------------------


def test_lock_advisory_tag_change_but_same_digest_preserves_generated_at(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Change the advisory tag but keep the digest the same (two tags
    pointing at the same manifest) → ``generated_at`` preserved via
    ``PinnedIdentifier::eq_content`` semantics.

    We publish a single package with ``cascade=True`` so ``1.0.0`` and
    ``1`` both resolve to the same image-index digest. Swapping the tag
    in ``ocx.toml`` between those two keeps the resolved digest
    identical.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_cascade"
    # Cascade pushes 1.0.0 and also tags 1, 1.0, latest at the same digest.
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=True)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )

    first = run_in(ocx, project, "lock")
    assert first.returncode == EXIT_SUCCESS, first.stderr
    first_text = _read_lock_text(project)
    first_generated_at = re.search(
        r'generated_at\s*=\s*"([^"]+)"', first_text
    ).group(1)
    first_leaves = _tool_leaf_digests(first_text, "tool")

    # Change advisory tag 1.0.0 → 1 (different tag, identical digest).
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1"
""",
    )
    second = run_in(ocx, project, "lock")
    assert second.returncode == EXIT_SUCCESS, second.stderr
    second_text = _read_lock_text(project)
    second_generated_at = re.search(
        r'generated_at\s*=\s*"([^"]+)"', second_text
    ).group(1)
    second_leaves = _tool_leaf_digests(second_text, "tool")

    assert first_leaves == second_leaves, (
        "leaf digests must be identical when tags point to the same manifest"
    )
    assert first_generated_at == second_generated_at, (
        "generated_at must be preserved when resolved content is unchanged"
    )


# ---------------------------------------------------------------------------
# 5. Non-existent tag → exit 79, transactional (no file written)
# ---------------------------------------------------------------------------


def test_lock_nonexistent_tag_exits_79_no_file_written(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` with a non-existent tag → exit 79 (NotFound);
    ``ocx.lock`` is **not** written (fully transactional).
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_missing"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:does-not-exist"
""",
    )

    result = run_in(ocx, project, "lock")

    assert result.returncode == EXIT_NOT_FOUND, (
        f"expected exit {EXIT_NOT_FOUND} for non-existent tag; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert not (project / "ocx.lock").exists(), (
        "ocx.lock must NOT be written when any tool fails to resolve"
    )


# ---------------------------------------------------------------------------
# 6. No ocx.toml → exit 64
# ---------------------------------------------------------------------------


def test_lock_no_toml_exits_64_usage_error(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` in a directory without ``ocx.toml`` (and no home
    fallback) → exit 64 with a ``no ocx.toml found`` message.

    The runner's ``OCX_HOME`` fixture is a fresh tmp dir, so the home
    fallback is guaranteed empty.
    """
    empty = tmp_path / "empty"
    empty.mkdir()

    result = run_in(ocx, empty, "lock")

    assert result.returncode == EXIT_USAGE, (
        f"expected exit {EXIT_USAGE} for missing ocx.toml; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    # Substring match, case-insensitive. The exact wording is the plan's
    # "no ocx.toml found" phrase but tolerant of surrounding context.
    assert "ocx.toml" in result.stderr.lower(), (
        f"stderr must mention ocx.toml; got:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 7. The subset surface is gone — --group / -g / --upgrade → exit 64
# ---------------------------------------------------------------------------


def test_lock_rejects_group_flag(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock --group ci`` is rejected by clap (exit 64): ``lock`` is a
    whole-file reconcile, never a subset. ``-g`` is also rejected. The
    existing ``ocx.lock`` (if any) is left untouched.

    Groups are a composition concern only, never a lock scope.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_lock_grpflag"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[group.ci.tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )

    for flag in ("--group", "-g"):
        result = run_in(ocx, project, "lock", flag, "ci")
        assert result.returncode == EXIT_USAGE, (
            f"`ocx lock {flag} ci` must be rejected (exit {EXIT_USAGE}); "
            f"got {result.returncode}\nstderr:\n{result.stderr}"
        )
        assert not (project / "ocx.lock").exists(), (
            "ocx.lock must not be written when a dropped flag is rejected"
        )


def test_lock_rejects_upgrade_flag(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock --upgrade`` is rejected by clap (exit 64): there is no
    migration flag — a lock written by an unsupported version is rejected
    outright (regenerate with ``ocx lock``). Use ``ocx update`` to force a
    re-resolve of every tag.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_lock_upgflag"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )

    result = run_in(ocx, project, "lock", "--upgrade")
    assert result.returncode == EXIT_USAGE, (
        f"`ocx lock --upgrade` must be rejected (exit {EXIT_USAGE}); "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )


# ---------------------------------------------------------------------------
# 10. Corrupt existing ocx.lock → exit 78
# ---------------------------------------------------------------------------


def test_lock_corrupt_existing_lock_exits_78(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` when the existing ``ocx.lock`` is corrupt/unreadable
    → exit 78 (ConfigError); the lock file is **not** replaced.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_corrupt"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )

    # Write a corrupt lock: not valid TOML, also schema-invalid.
    corrupt_body = "!! not toml at all !!\n<<<<<>>>>> invalid\n"
    (project / "ocx.lock").write_text(corrupt_body)

    result = run_in(ocx, project, "lock")

    assert result.returncode == EXIT_CONFIG, (
        f"expected exit {EXIT_CONFIG} for corrupt ocx.lock; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    # Lock file must not be replaced — read back and confirm bytes.
    assert (project / "ocx.lock").read_text() == corrupt_body, (
        "corrupt ocx.lock must be preserved (not replaced) when parse fails"
    )


# ---------------------------------------------------------------------------
# 11. .gitattributes note — emitted when line missing, suppressed when present
# ---------------------------------------------------------------------------


def test_lock_gitattributes_note_emitted_when_line_missing(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``.gitattributes`` note on stderr:
       - appears when ``ocx.lock merge=union`` is absent (no file, or
         file present but line missing),
       - does NOT appear when the line is present.

    Each run is independent: the note is non-fatal and emitted every
    run without the line (plan line 599 clarifies it is NOT one-shot).
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_gitattr"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    # --- Case A: no .gitattributes file at all → note emitted -----------
    proj_a = tmp_path / "proj_a"
    proj_a.mkdir()
    write_ocx_toml(
        proj_a,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )
    a = run_in(ocx, proj_a, "lock")
    assert a.returncode == EXIT_SUCCESS, a.stderr
    assert "ocx.lock merge=union" in a.stderr, (
        "note must appear when .gitattributes is missing; "
        f"stderr:\n{a.stderr}"
    )

    # --- Case B: .gitattributes present but line absent → note emitted --
    proj_b = tmp_path / "proj_b"
    proj_b.mkdir()
    write_ocx_toml(
        proj_b,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )
    (proj_b / ".gitattributes").write_text("*.rs diff=rust\n")
    b = run_in(ocx, proj_b, "lock")
    assert b.returncode == EXIT_SUCCESS, b.stderr
    assert "ocx.lock merge=union" in b.stderr, (
        "note must appear when .gitattributes exists but lacks the line; "
        f"stderr:\n{b.stderr}"
    )

    # --- Case C: .gitattributes contains the line → note suppressed -----
    proj_c = tmp_path / "proj_c"
    proj_c.mkdir()
    write_ocx_toml(
        proj_c,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )
    (proj_c / ".gitattributes").write_text(
        "*.rs diff=rust\nocx.lock merge=union\n"
    )
    c = run_in(ocx, proj_c, "lock")
    assert c.returncode == EXIT_SUCCESS, c.stderr
    assert "ocx.lock merge=union" not in c.stderr, (
        "note must be suppressed when the line is already present; "
        f"stderr:\n{c.stderr}"
    )


# ---------------------------------------------------------------------------
# W16-1. --project flag is respected (context plumbing)
# ---------------------------------------------------------------------------


def test_lock_project_flag_uses_explicit_config_not_cwd(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx --project /explicit/path/ocx.toml lock`` must use the config at
    the explicit path, write ``ocx.lock`` next to it, and NOT write anything
    next to the CWD-discovered config.

    Traces W16 (Context plumbing): the ``--project`` flag must flow all the
    way from ``ContextOptions`` through ``Context::project_path()`` into
    ``ProjectConfig::resolve``.
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_proj_a"
    repo_b = f"t_{short}_proj_b"
    make_package(ocx, repo_a, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_b, "1.0.0", tmp_path, cascade=False)

    # CWD project: contains tool_a.
    cwd_proj = tmp_path / "default"
    cwd_proj.mkdir()
    write_ocx_toml(
        cwd_proj,
        f"""\
[tools]
tool_a = "{ocx.registry}/{repo_a}:1.0.0"
""",
    )

    # Explicit project: contains tool_b.
    explicit_proj = tmp_path / "explicit"
    explicit_proj.mkdir()
    explicit_toml = write_ocx_toml(
        explicit_proj,
        f"""\
[tools]
tool_b = "{ocx.registry}/{repo_b}:1.0.0"
""",
    )

    result = _run_lock_with_project(ocx, cwd_proj, explicit_toml)

    assert result.returncode == EXIT_SUCCESS, (
        f"--project lock must succeed; rc={result.returncode}\nstderr:\n{result.stderr}"
    )

    # Lock must be written beside the explicit config.
    assert (explicit_proj / "ocx.lock").is_file(), (
        "ocx.lock must be written next to the explicit --project path"
    )
    explicit_lock = _read_lock_text(explicit_proj)
    assert 'name = "tool_b"' in explicit_lock, (
        "explicit project's tool must be in the lock file"
    )
    assert 'name = "tool_a"' not in explicit_lock, (
        "CWD project's tool must NOT be in the explicit lock file"
    )

    # No lock must be written in the CWD project directory.
    assert not (cwd_proj / "ocx.lock").exists(), (
        "ocx.lock must NOT be written in the CWD project directory"
    )


# ---------------------------------------------------------------------------
# W16-2. Whole-file lock resolves the root [tools] table AND every group
# ---------------------------------------------------------------------------


def test_lock_resolves_root_and_all_groups(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock`` (whole-file) resolves both the root ``[tools]`` table AND
    every ``[group.*]`` table, producing a merged lockfile. There is no
    subset surface — every declared binding is locked.
    """
    short = uuid4().hex[:8]
    repo_cmake = f"t_{short}_cmake"
    repo_ruff = f"t_{short}_ruff"
    make_package(ocx, repo_cmake, "3.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_ruff, "0.11.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
cmake = "{ocx.registry}/{repo_cmake}:3.0.0"

[group.dev.tools]
ruff = "{ocx.registry}/{repo_ruff}:0.11.0"
""",
    )

    # Whole-file `ocx lock` → both root [tools] and [group.dev] resolved.
    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_SUCCESS, (
        f"whole-file lock must succeed; rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    lock_text = _read_lock_text(project)
    assert 'name = "cmake"' in lock_text, (
        "root [tools] cmake must be present in the whole-file lock"
    )
    assert 'name = "ruff"' in lock_text, (
        "[group.dev] ruff must be present in the whole-file lock"
    )


# ---------------------------------------------------------------------------
# W16-3. Same binding name across groups: both group entries lock independently.
# ---------------------------------------------------------------------------


def test_lock_same_name_across_groups_locks_both_entries(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """The same binding name in ``[tools]`` and ``[group.dev]`` with identical
    identifier content is not a parse-time error; whole-file ``ocx lock``
    succeeds and records a ``(group, name)`` entry for each.

    Identity in ``ocx.toml`` is now ``(group, name)`` — see plan D1.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_same"
    make_package(ocx, repo, "3.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
cmake = "{ocx.registry}/{repo}:3.0.0"

[group.dev.tools]
cmake = "{ocx.registry}/{repo}:3.0.0"
""",
    )

    result = run_in(ocx, project, "lock")

    assert result.returncode == EXIT_SUCCESS, (
        f"same name across groups with identical content must succeed; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert (project / "ocx.lock").exists(), "ocx.lock must be written"


# Compose-time conflict (different content across groups when both selected) is
# unit-tested in `crates/ocx_project/src/compose.rs::tests::
# compose_errors_on_duplicate_binding_across_groups_with_different_content`.
# Acceptance coverage will land alongside the CLI command that calls
# `compose_tool_set` (env/exec); none of the current commands do.


# ---------------------------------------------------------------------------
# Cluster D.3 — `ocx lock --check` (no-op verification)
# ---------------------------------------------------------------------------


def test_lock_check_succeeds_on_current(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx lock --check`` against an `ocx.toml` whose `ocx.lock` is current
    (declaration_hash matches) exits 0 without writing anything.

    Cluster D.3 — CI primitive for "is the lock committed and current?"
    verification. No re-resolution, no writes.
    """
    repo_a, tag_a, repo_b, tag_b = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
beta = "{ocx.registry}/{repo_b}:{tag_b}"
""",
    )

    # First write the lock. Then snapshot its bytes; --check must not change them.
    write = run_in(ocx, project, "lock")
    assert write.returncode == EXIT_SUCCESS, write.stderr
    before = _read_lock_bytes(project)

    check = run_in(ocx, project, "lock", "--check")
    assert check.returncode == EXIT_SUCCESS, (
        f"ocx lock --check on a current lock must exit 0; "
        f"rc={check.returncode}\nstderr:\n{check.stderr}"
    )
    after = _read_lock_bytes(project)
    assert before == after, "ocx lock --check must NOT modify ocx.lock"


def test_lock_check_exits_88_on_drift(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx lock --check`` after `ocx.toml` mutates without `ocx lock`
    exits 88 (PendingWork) and does not write to the lock file.

    Cluster D.3 — drift signal for CI: catches "developer edited
    ocx.toml but forgot to commit ocx.lock".
    """
    repo_a, tag_a, repo_b, tag_b = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
""",
    )
    write = run_in(ocx, project, "lock")
    assert write.returncode == EXIT_SUCCESS, write.stderr
    before = _read_lock_bytes(project)

    # Drift the manifest WITHOUT re-running `ocx lock`.
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
beta = "{ocx.registry}/{repo_b}:{tag_b}"
""",
    )

    check = run_in(ocx, project, "lock", "--check")
    assert check.returncode == 88, (
        f"ocx lock --check on a stale lock must exit 88 (PendingWork); "
        f"rc={check.returncode}\nstderr:\n{check.stderr}"
    )
    assert "ocx.lock would change to match ocx.toml; run `ocx lock` to apply" in check.stderr, check.stderr
    assert "ERROR" not in check.stderr, f"drift under --check is an answer, not an error:\n{check.stderr}"
    after = _read_lock_bytes(project)
    assert before == after, "ocx lock --check must NOT mutate ocx.lock on drift"


def test_lock_check_json_drift_has_empty_stdout_and_exits_88(ocx: OcxRunner, tmp_path: Path) -> None:
    """Under ``--format json`` drift is still a verdict: exit 88, stdout empty (``lock --check``
    has no report), no error document."""
    repo_a, tag_a, repo_b, tag_b = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(project, f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
""")
    assert run_in(ocx, project, "lock").returncode == EXIT_SUCCESS
    write_ocx_toml(project, f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
beta = "{ocx.registry}/{repo_b}:{tag_b}"
""")

    check = run_in(ocx, project, "--format", "json", "lock", "--check")
    assert check.returncode == 88, f"rc={check.returncode}\nstderr:\n{check.stderr}"
    assert check.stdout == "", check.stdout
    assert "ocx.lock would change to match ocx.toml; run `ocx lock` to apply" in check.stderr, check.stderr


def test_lock_check_exits_78_on_missing_lock(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx lock --check`` when `ocx.lock` is absent exits 78 (ConfigError)
    and produces no lock file.

    Cluster D.3 — "lock missing" gate matches `ocx pull`/`ocx exec`
    behaviour: `--check` is a verifier, not a creator.
    """
    repo_a, tag_a, _, _ = _two_pushed_tools(ocx, tmp_path)
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
alpha = "{ocx.registry}/{repo_a}:{tag_a}"
""",
    )

    check = run_in(ocx, project, "lock", "--check")
    assert check.returncode == 78, (
        f"ocx lock --check with no lock present must exit 78 (ConfigError); "
        f"rc={check.returncode}\nstderr:\n{check.stderr}"
    )
    assert not (project / "ocx.lock").exists(), (
        "ocx lock --check must not create ocx.lock"
    )


# ---------------------------------------------------------------------------
# Eager materialization — Phase-5 contracts
# ---------------------------------------------------------------------------


def _candidate_path(ocx: OcxRunner, repo: str, tag: str) -> Path:
    """Return the expected candidate-symlink path for ``repo:tag``."""
    return (
        Path(ocx.ocx_home)
        / "symlinks"
        / registry_dir(ocx.registry)
        / repo
        / "candidates"
        / tag
    )


def _single_tool_project(
    ocx: OcxRunner, tmp_path: Path
) -> tuple[Path, str, str]:
    """Publish one tool and return ``(project_dir, repo, tag)``.

    The project directory contains only ``ocx.toml``; NO ``ocx.lock`` yet.
    We deliberately use `ocx lock` to create the lock rather than `ocx add`
    so the test setup is independent of `add`'s eager-default.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_eager"
    tag = "1.0.0"
    make_package(ocx, repo, tag, tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:{tag}"
""",
    )
    return project, repo, tag


def test_lock_eager_default_warms_object_store_without_symlinks(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """REGRESSION GUARD: ``ocx lock`` (no flags) pre-warms the object store
    after writing the lock, but creates **no** candidate or `current`
    symlinks.

    Locks in the new toolchain-mutator invariant:
    ``project_context.rs::materialize_lock`` calls ``pull_all``, never
    ``install_all``. Project-tier resolution walks ``ocx.lock``, so a
    candidate symlink here would only be a second, redundant GC root that
    breaks ``ocx clean --force`` (see test_clean_project_backlinks).
    """
    project, repo, tag = _single_tool_project(ocx, tmp_path)

    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx lock failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert (project / "ocx.lock").is_file(), "ocx.lock must be written"

    assert packages_present_count(ocx) >= 1, (
        "eager ocx lock must pre-warm the object store"
    )
    candidate = _candidate_path(ocx, repo, tag)
    assert_not_exists(candidate)


def test_lock_no_pull_skips_install(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock --no-pull`` writes the lock and leaves the object store
    cold. No candidate symlink under either eager or lazy paths anymore;
    cold-store is the only eager-vs-lazy observable.

    Plan Phase-5 Step 3.2 contract.
    """
    project, repo, tag = _single_tool_project(ocx, tmp_path)

    result = run_in(ocx, project, "lock", "--no-pull")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx lock --no-pull failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert (project / "ocx.lock").is_file(), "ocx.lock must be written even with --no-pull"

    assert packages_present_count(ocx) == 0, (
        "ocx lock --no-pull must not warm the object store"
    )
    candidate = _candidate_path(ocx, repo, tag)
    assert_not_exists(candidate)


def test_lock_pull_then_no_pull_last_wins_no_install(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock --pull --no-pull`` → ``--no-pull`` wins (POSIX last-wins);
    object store stays cold, no candidate symlink.

    Plan Phase-5 Step 3.2 last-wins contract.
    """
    project, repo, tag = _single_tool_project(ocx, tmp_path)

    result = run_in(ocx, project, "lock", "--pull", "--no-pull")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx lock --pull --no-pull failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert (project / "ocx.lock").is_file(), "ocx.lock must be written"

    assert packages_present_count(ocx) == 0, (
        "--no-pull must win: object store stays cold"
    )
    candidate = _candidate_path(ocx, repo, tag)
    assert_not_exists(candidate)


def test_lock_no_pull_then_pull_last_wins_installs(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx lock --no-pull --pull`` → ``--pull`` wins (POSIX last-wins);
    object store warms, candidate symlink remains absent.

    Plan Phase-5 Step 3.2 last-wins contract.
    """
    project, repo, tag = _single_tool_project(ocx, tmp_path)

    result = run_in(ocx, project, "lock", "--no-pull", "--pull")
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx lock --no-pull --pull failed: rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert (project / "ocx.lock").is_file(), "ocx.lock must be written"

    assert packages_present_count(ocx) >= 1, (
        "--pull must win: object store warms"
    )
    candidate = _candidate_path(ocx, repo, tag)
    assert_not_exists(candidate)


# ---------------------------------------------------------------------------
# V1/V2 locks are rejected outright — no migration, no bridged read (D3/D5)
# ---------------------------------------------------------------------------


def test_lock_rejects_committed_v1_lock_with_regenerate_hint(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A committed **V1** lock (``lock_version = 1`` with a single ``pinned``
    index digest per tool) is rejected outright by any ``ocx`` invocation
    that reads it — never bridged, never silently upgraded. The error names
    the found version and the ``ocx lock`` regenerate remedy (the entire
    migration story per the pre-1.0 no-back-compat policy).
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_v1rej"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )

    fake_index_digest = "0" * 64
    (project / "ocx.lock").write_text(
        f"""\
[metadata]
lock_version = 1
declaration_hash_version = 1
declaration_hash = "sha256:{"d" * 64}"
generated_by = "ocx 0.3.0"
generated_at = "2026-01-01T00:00:00Z"

[[tool]]
name = "tool"
group = "default"
pinned = "{ocx.registry}/{repo}@sha256:{fake_index_digest}"
"""
    )

    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_CONFIG, (
        f"a V1 lock must be rejected (exit {EXIT_CONFIG}); "
        f"got rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "ocx lock" in result.stderr, (
        f"the error must name the `ocx lock` regenerate remedy; stderr:\n{result.stderr}"
    )
    # The rejected lock is left untouched on disk — no partial rewrite.
    lock_after = (project / "ocx.lock").read_text()
    assert "lock_version = 1" in lock_after, (
        f"a rejected lock must not be rewritten; lock after:\n{lock_after}"
    )


def test_lock_rejects_committed_v2_lock_with_regenerate_hint(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A committed **V2** lock (canonical-key-free per-platform leaf map, the
    format V3 superseded) is likewise rejected outright — V3 is the only
    version this build reads or writes.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_v2rej"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )

    fake_leaf_digest = "0" * 64
    (project / "ocx.lock").write_text(
        f"""\
[metadata]
lock_version = 2
declaration_hash_version = 1
declaration_hash = "sha256:{"d" * 64}"
generated_by = "ocx 0.3.0"
generated_at = "2026-01-01T00:00:00Z"

[[tool]]
name = "tool"
group = "default"
repository = "{ocx.registry}/{repo}"

[tool.platforms]
"linux/amd64" = "sha256:{fake_leaf_digest}"
"""
    )

    result = run_in(ocx, project, "lock")
    assert result.returncode == EXIT_CONFIG, (
        f"a V2 lock must be rejected (exit {EXIT_CONFIG}); "
        f"got rc={result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "ocx lock" in result.stderr, (
        f"the error must name the `ocx lock` regenerate remedy; stderr:\n{result.stderr}"
    )


@pytest.mark.requires_testing_build
def test_fault_injected_add_rolls_back_committed_lock_without_panic(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A fault-injected ``ocx add`` rolls the lock back to its
    **byte-identical** predecessor on a failure after the lock rename — the
    mutation guard captures the predecessor's raw bytes at acquisition time
    and restores them verbatim, regardless of what the predecessor's shape
    is (a V1/`LegacyIndex` predecessor was the historical regression class
    this guards; that shape no longer exists at all, but the general rollback
    contract remains load-bearing).

    Setup: publish two packages, ``ocx lock`` the first to establish a
    predecessor, then a fault-injected ``ocx add`` of the second
    (``__OCX_TESTING_FAULT=after_lock_write``) reaches the commit's post-lock-
    rename rollback boundary.
    """
    short = uuid4().hex[:8]
    repo_existing = f"t_{short}_rollpred"
    repo_added = f"t_{short}_rolladd"
    make_package(ocx, repo_existing, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_added, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
existing = "{ocx.registry}/{repo_existing}:1.0.0"
""",
    )

    warm = run_in(ocx, project, "lock")
    assert warm.returncode == EXIT_SUCCESS, (
        f"setup lock failed: rc={warm.returncode}\nstderr:\n{warm.stderr}"
    )
    predecessor_bytes = _read_lock_bytes(project)

    # Fault-injected add of the SECOND package: resolution succeeds, the new
    # lock is renamed into place, then the fault fires before the manifest
    # rewrite → the commit rolls the lock back to the predecessor bytes.
    cmd = [str(ocx.binary), "add", f"{ocx.registry}/{repo_added}:1.0.0"]
    failed = subprocess.run(
        cmd,
        cwd=project,
        capture_output=True,
        text=True,
        env={**ocx.env, "__OCX_TESTING_FAULT": "after_lock_write"}, check=False,
    )

    assert failed.returncode != EXIT_SUCCESS, (
        f"fault-injected add must fail; got rc={failed.returncode}, "
        f"stderr={failed.stderr!r}"
    )
    assert "panic" not in failed.stderr.lower(), (
        f"rollback must not panic; stderr:\n{failed.stderr}"
    )

    rolled_back_bytes = _read_lock_bytes(project)
    assert rolled_back_bytes == predecessor_bytes, (
        "rollback must restore the committed lock byte-for-byte; "
        f"before={predecessor_bytes!r}\nafter={rolled_back_bytes!r}"
    )
    toml_after = (project / "ocx.toml").read_text()
    assert repo_added not in toml_after, (
        f"manifest must not contain the orphaned binding after rollback; got:\n{toml_after}"
    )


def test_lock_offline_uncached_dirty_exits_non_zero(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Bare ``ocx --offline lock`` against a dirty V3 lock whose leaf digest
    is NOT in the local cache exits non-zero without making any network call.

    Offline/frozen + uncached → ``PolicyResolutionBlocked`` (81) or
    ``TagNotFound`` (79); both prove no network call succeeded. The fake
    declaration_hash makes the lock dirty, so bare ``ocx lock`` re-resolves
    the declared tag — refused offline rather than silently fetched.

    Setup: hand-author an ``ocx.toml`` pointing at a fake registry path + a
    V3 lock with a stale declaration_hash and a fake (never-fetched) leaf
    digest. No ``make_package`` or ``index update`` is called so OCX_HOME has
    no index data for this tool.

    We verify:
    - exit code classifies as a no-network refusal (79 or 81)
    - ``ocx.lock`` on disk is unchanged (no partial rewrite)
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_upggone"
    fake_registry = "fake.registry.invalid"  # unreachable by construction

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{fake_registry}/{repo}:1.0.0"
""",
    )

    # Hand-author a V3 lock with a stale declaration_hash + fake leaf digest.
    fake_leaf_digest = "a" * 64
    v3_lock_text = f"""\
[metadata]
lock_version = 3
declaration_hash_version = 1
declaration_hash = "sha256:{"d" * 64}"
generated_by = "ocx 0.3.0"
generated_at = "2026-01-01T00:00:00Z"

[[tool]]
name = "tool"
group = "default"
repository = "{fake_registry}/{repo}"

[tool.platforms]
"linux/amd64" = "sha256:{fake_leaf_digest}"
"""
    (project / "ocx.lock").write_text(v3_lock_text)

    cmd = [str(ocx.binary), "--offline", "lock"]
    result = subprocess.run(
        cmd,
        cwd=project,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    # Pin the contract, not just "any error": offline + uncached must classify
    # as PolicyResolutionBlocked (81) or TagNotFound (79) — both prove no network
    # call succeeded.  A regression to generic Failure (1) or a 0 exit must fail
    # this test.
    assert result.returncode in (79, 81), (
        f"ocx --offline lock with uncached index must exit 79 or 81; "
        f"got {result.returncode}\nstderr:\n{result.stderr}"
    )
    # The lock on disk must be unchanged — no partial rewrite was committed.
    lock_after = (project / "ocx.lock").read_text()
    assert lock_after == v3_lock_text, (
        f"a failed lock must not rewrite the lock; lock after:\n{lock_after}"
    )


# ---------------------------------------------------------------------------
# Gap 2 — re-lock platform appears/disappears (ADR validation item d)
# ---------------------------------------------------------------------------


def test_relock_new_platform_lock_is_noop_update_adds_key(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Pushing a second platform under the same tag is a moving-content change
    with a byte-identical ``ocx.toml``. A clean ``ocx lock`` must NOT pick it up
    (pin preserved); ``ocx update`` does (whole-file forced bump adds the new
    platform key).

    ADR per-platform-lock-pinning validation item (d), revised for the
    lock-vs-update distinction: a newly-shipped platform under an unchanged tag
    appears as an added key on ``ocx update`` — not on a clean ``ocx lock``,
    which carries the existing pin forward verbatim.

    Setup: push platform A → ``ocx lock --no-pull`` → record the
    set of leaf digests → push platform B under the same repo:tag
    → re-index → assert a clean ``ocx lock --no-pull`` is a
    no-op (still one leaf) → ``ocx update --no-pull`` → assert the lock now
    carries TWO platform keys and ``generated_at`` advanced (content changed).

    NOTE — ``test_lock_relock_dropped_platform_removes_key`` is NOT written
    here because the registry harness has no delete/untag capability: OCX's
    push pipeline calls ``retain(entry.platform != platform)`` on the existing
    index and re-points the tag, so platforms can only be *added* via the
    push API.  Simulating a drop would require the registry to expose a
    manifest-delete endpoint, which ``registry:2`` does not surface to OCX.
    The dropped-key signal is tested at the unit level by manipulating the
    in-memory platforms map directly.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_relock"
    tag = "1.0.0"

    # Push the first platform (linux/amd64 or whatever the host is).
    make_package(ocx, repo, tag, tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:{tag}"
""",
    )

    first_lock = run_in(ocx, project, "lock", "--no-pull")
    assert first_lock.returncode == EXIT_SUCCESS, (
        f"first lock failed: rc={first_lock.returncode}\nstderr:\n{first_lock.stderr}"
    )
    first_text = _read_lock_text(project)
    first_leaves = set(_leaf_digests(first_text))
    first_at_match = re.search(r'generated_at\s*=\s*"([^"]+)"', first_text)
    assert first_at_match, "generated_at must be present in first lock"
    first_generated_at = first_at_match.group(1)
    assert len(first_leaves) == 1, (
        f"first push (one platform) must produce exactly one leaf; got {first_leaves}"
    )

    # Push a SECOND, distinct platform under the same repo:tag.  We use
    # a platform other than the host's; the push merges
    # into the existing index rather than starting fresh.
    # A distinct ``tmp_path`` subdirectory is required so that make_package
    # does not try to re-create ``pkg-{repo}-{tag}/bin/`` which already
    # exists from the first call.
    second_platform = next(
        p for p in ("linux/arm64", "linux/amd64") if p != current_platform()
    )
    make_package(
        ocx, repo, tag, tmp_path / "second",
        cascade=False,
        platform=second_platform,
    )

    # Re-index so the local index sees the updated manifest.
    ocx.plain("index", "update", repo)

    # A clean `ocx lock` (ocx.toml unchanged → declaration_hash still matches)
    # must carry the existing pin forward verbatim — it must NOT pick up the
    # newly-shipped platform. That is the moving-content advance reserved for
    # `ocx update`.
    clean_relock = run_in(ocx, project, "lock", "--no-pull")
    assert clean_relock.returncode == EXIT_SUCCESS, (
        f"clean relock failed: rc={clean_relock.returncode}\nstderr:\n{clean_relock.stderr}"
    )
    clean_leaves = set(_leaf_digests(_read_lock_text(project)))
    assert clean_leaves == first_leaves, (
        "a clean `ocx lock` must NOT pick up the newly-shipped platform "
        f"(pin preserved); got {clean_leaves}, expected {first_leaves}"
    )

    # `ocx update` is the whole-file forced bump that re-resolves the tag and
    # picks up the new platform key.
    update = subprocess.run(
        _ocx_cmd(ocx, "update", "--no-pull"),
        cwd=project,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    assert update.returncode == EXIT_SUCCESS, (
        f"update after adding platform failed: "
        f"rc={update.returncode}\nstderr:\n{update.stderr}"
    )
    second_text = _read_lock_text(project)
    second_leaves = set(_leaf_digests(second_text))

    assert len(second_leaves) == 2, (
        f"after adding {second_platform}, `ocx update` must carry two platform "
        f"leaves; got {second_leaves}"
    )
    assert first_leaves.issubset(second_leaves), (
        "the original platform's leaf must be preserved when a new platform is added"
    )

    second_at_match = re.search(r'generated_at\s*=\s*"([^"]+)"', second_text)
    assert second_at_match, "generated_at must be present in the updated lock"
    second_generated_at = second_at_match.group(1)
    assert second_generated_at != first_generated_at, (
        "generated_at must advance when the platforms map content changes "
        f"(first={first_generated_at!r}, second={second_generated_at!r})"
    )


# ---------------------------------------------------------------------------
# lock_version 4 — each entry records the ocx.toml spelling it was resolved from
# ---------------------------------------------------------------------------


def _as_v3(lock_text: str) -> str:
    """Rewrite a freshly written lock into the v3 shape: drop ``declared``,
    set ``lock_version = 3``. A no-op on a lock that is already v3."""
    kept = [line for line in lock_text.splitlines() if not line.startswith("declared = ")]
    return "\n".join(kept).replace("lock_version = 4", "lock_version = 3") + "\n"


def test_lock_after_toml_edit_resolves_only_the_edited_binding(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Editing one binding's tag in ``ocx.toml`` re-resolves that binding and
    carries every other pin forward, even when another tag moved upstream.
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_edit_a"
    repo_b = f"t_{short}_edit_b"
    make_package(ocx, repo_a, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_a, "2.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_b, "1.0.0", tmp_path, cascade=True)

    project = tmp_path / "proj"
    project.mkdir()
    toml_template = f"""\
[tools]
a = "{ocx.registry}/{repo_a}:{{a_tag}}"
b = "{ocx.registry}/{repo_b}:latest"
"""
    write_ocx_toml(project, toml_template.format(a_tag="1.0.0"))
    first = run_in(ocx, project, "lock", "--no-pull")
    assert first.returncode == EXIT_SUCCESS, first.stderr
    first_text = _read_lock_text(project)
    first_a = _tool_leaf_digests(first_text, "a")
    first_b = _tool_leaf_digests(first_text, "b")

    # B's moving tag advances upstream (and in the local index); A's declaration changes.
    make_package(ocx, repo_b, "2.0.0", tmp_path, cascade=True)
    write_ocx_toml(project, toml_template.format(a_tag="2.0.0"))

    second = run_in(ocx, project, "lock", "--no-pull")
    assert second.returncode == EXIT_SUCCESS, second.stderr
    second_text = _read_lock_text(project)

    assert _tool_leaf_digests(second_text, "a") != first_a, (
        "the edited binding 'a' must re-resolve to its new tag"
    )
    assert _tool_leaf_digests(second_text, "b") == first_b, (
        "the untouched binding 'b' must keep its pin although its tag moved upstream"
    )


def test_lock_migrates_a_clean_v3_lock_without_the_registry(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A current v3 lock is rewritten as v4 by ``ocx lock``: ``declared`` on
    every entry, identical digests, no registry contact (``--offline``).
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_mig_a"
    repo_b = f"t_{short}_mig_b"
    make_package(ocx, repo_a, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_b, "2.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
a = "{ocx.registry}/{repo_a}:1.0.0"
b = "{ocx.registry}/{repo_b}:2.0.0"
""",
    )
    first = run_in(ocx, project, "lock", "--no-pull")
    assert first.returncode == EXIT_SUCCESS, first.stderr
    v3_text = _as_v3(_read_lock_text(project))
    (project / "ocx.lock").write_text(v3_text)
    leaves_before = sorted(_leaf_digests(v3_text))

    offline = subprocess.run(
        _ocx_cmd(ocx, "--offline", "lock", "--no-pull"),
        cwd=project,
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    assert offline.returncode == EXIT_SUCCESS, (
        f"a clean v3 lock must migrate without the registry; rc={offline.returncode}\n"
        f"stderr:\n{offline.stderr}"
    )
    migrated = _read_lock_text(project)
    assert "lock_version = 4" in migrated, f"lock must be v4 after ocx lock:\n{migrated}"
    assert f'declared = "{ocx.registry}/{repo_a}:1.0.0"' in migrated
    assert f'declared = "{ocx.registry}/{repo_b}:2.0.0"' in migrated
    assert sorted(_leaf_digests(migrated)) == leaves_before, "migration must not move a digest"


def test_read_only_commands_leave_a_v3_lock_untouched(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx exec``, ``ocx env`` and ``ocx pull`` read a v3 lock and never
    upgrade it: the file stays v3, byte-identical.
    """
    short = uuid4().hex[:8]
    repo = f"t_{short}_ro"
    make_package(ocx, repo, "1.0.0", tmp_path, cascade=False)

    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(
        project,
        f"""\
[tools]
tool = "{ocx.registry}/{repo}:1.0.0"
""",
    )
    first = run_in(ocx, project, "lock")
    assert first.returncode == EXIT_SUCCESS, first.stderr
    (project / "ocx.lock").write_text(_as_v3(_read_lock_text(project)))
    v3_bytes = _read_lock_bytes(project)

    for args in (
        ["exec", "--", sys.executable, "-c", "pass"],
        ["env"],
        ["pull"],
    ):
        result = subprocess.run(
            _ocx_cmd(ocx, *args),
            cwd=project,
            capture_output=True,
            text=True,
            env=ocx.env, check=False,
        )
        assert result.returncode == EXIT_SUCCESS, (
            f"ocx {args[0]} failed on a v3 lock: rc={result.returncode}\n"
            f"stderr:\n{result.stderr}"
        )
        assert _read_lock_bytes(project) == v3_bytes, (
            f"ocx {args[0]} must not rewrite a v3 lock"
        )


def test_lock_re_resolves_every_binding_of_a_drifted_v3_lock_and_says_so(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A v3 lock records no ``declared`` tags, so once ``ocx.toml`` drifts no
    pin can be proved unchanged: ``ocx lock`` re-resolves every binding, writes
    v4 and names the reason on stderr.
    """
    short = uuid4().hex[:8]
    repo_a = f"t_{short}_v3d_a"
    repo_b = f"t_{short}_v3d_b"
    make_package(ocx, repo_a, "1.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_a, "2.0.0", tmp_path, cascade=False)
    make_package(ocx, repo_b, "1.0.0", tmp_path, cascade=True)

    project = tmp_path / "proj"
    project.mkdir()
    toml_template = f"""\
[tools]
a = "{ocx.registry}/{repo_a}:{{a_tag}}"
b = "{ocx.registry}/{repo_b}:latest"
"""
    write_ocx_toml(project, toml_template.format(a_tag="1.0.0"))
    first = run_in(ocx, project, "lock", "--no-pull")
    assert first.returncode == EXIT_SUCCESS, first.stderr
    (project / "ocx.lock").write_text(_as_v3(_read_lock_text(project)))
    first_b = _tool_leaf_digests(_read_lock_text(project), "b")

    # b's moving tag advances upstream; only a's declaration is edited.
    make_package(ocx, repo_b, "2.0.0", tmp_path, cascade=True)
    write_ocx_toml(project, toml_template.format(a_tag="2.0.0"))

    second = run_in(ocx, project, "lock", "--no-pull")
    assert second.returncode == EXIT_SUCCESS, second.stderr
    assert "carries no declared tags; re-resolving every binding" in second.stderr, second.stderr
    second_text = _read_lock_text(project)
    assert "lock_version = 4" in second_text, second_text
    assert _tool_leaf_digests(second_text, "b") != first_b, (
        "a drifted v3 lock proves no pin unchanged, so the untouched binding 'b' re-resolves too"
    )


# ---------------------------------------------------------------------------
# `required-platforms`: no command writes a lock that misses a build for one
# ---------------------------------------------------------------------------

EXIT_STALE = 88


def _other() -> str:
    """A platform whose OS is never the host's."""
    return "linux/arm64" if current_platform().startswith("darwin/") else "darwin/arm64"


def _publish_for(ocx: OcxRunner, tmp_path: Path, *platforms: str, repo: str = "", tag: str = "1.0.0") -> PackageInfo:
    repo = repo or f"t_{uuid4().hex[:8]}_req"
    for platform in platforms:
        pkg = make_package(ocx, repo, tag, tmp_path / uuid4().hex[:8], cascade=False, platform=platform)
    return pkg


def _project_toml(tools: dict[str, str], required: list[str] | None = None, group: str = "tools") -> str:
    head = f"required-platforms = {json.dumps(required)}\n\n" if required is not None else ""
    return head + f"[{group}]\n" + "".join(f"{name} = {value}\n" for name, value in tools.items())


def _listed(pkg: PackageInfo, *values: str) -> str:
    return f'{{ package = "{pkg.fq}", platforms = {json.dumps(list(values))} }}'


def _plain(pkg: PackageInfo) -> str:
    return f'"{pkg.fq}"'


def _locked(ocx: OcxRunner, tmp_path: Path, body: str) -> Path:
    project = tmp_path / "proj"
    project.mkdir()
    write_ocx_toml(project, body)
    _succeeds(ocx, project, "lock", "--no-pull")
    return project


def _succeeds(ocx: OcxRunner, project: Path, *args: str) -> None:
    result = run_in(ocx, project, *args)
    assert result.returncode == EXIT_SUCCESS, f"{args}: rc={result.returncode}\n{result.stderr}{result.stdout}"


def _refused(ocx: OcxRunner, project: Path, *args: str, names: tuple[str, ...]) -> None:
    """``args`` exits 78 ``required_platform_missing``, names ``names`` and writes neither file."""
    before = ((project / "ocx.toml").read_bytes(), _read_lock_bytes(project))

    result = run_in(ocx, project, "--format", "json", *args)

    conformance.observe(("--format", "json", *args), result.stdout, result.returncode)
    output = result.stdout + result.stderr
    assert result.returncode == EXIT_CONFIG, f"{args}: rc={result.returncode}\n{output}"
    assert json.loads(result.stdout)["error"]["detail"] == "required_platform_missing", output
    for name in names:
        assert name in output, output
    # The terminal boundary writes a newline inside a message as a literal `\u{a}`.
    assert "\\u{" not in output, output
    assert ((project / "ocx.toml").read_bytes(), _read_lock_bytes(project)) == before, f"{args} wrote a file"


def _drop_recorded_platform(project: Path, name: str, platform: str) -> None:
    # Edited by hand because no command writes this state; a clean git merge of two lock files can.
    text = _read_lock_text(project)
    start = text.index(f'name = "{name}"')
    head, tail = text[:start], text[start:]
    tail, count = re.subn(rf'(?m)^"{re.escape(platform)}" = "sha256:[0-9a-f]+"\n', "", tail, count=1)
    assert count == 1, f"no {platform} leaf to drop for {name}:\n{text}"
    (project / "ocx.lock").write_text(head + tail)


def _gapped_project(ocx: OcxRunner, tmp_path: Path, group: str = "tools") -> Path:
    """A lock whose hash matches but which lacks ``gappy``'s build for the required platform."""
    pkg = _publish_for(ocx, tmp_path, current_platform(), _other())
    project = _locked(ocx, tmp_path, _project_toml({"gappy": _plain(pkg)}, [_other()], group))
    _drop_recorded_platform(project, "gappy", _other())
    return project


def test_lock_refuses_a_required_platform_without_a_build(ocx: OcxRunner, tmp_path: Path) -> None:
    pkg = _publish_for(ocx, tmp_path, current_platform())
    project = _locked(ocx, tmp_path, _project_toml({"hostonly": _plain(pkg)}))
    write_ocx_toml(project, _project_toml({"hostonly": _plain(pkg)}, [_other()]))

    _refused(ocx, project, "lock", names=("hostonly", _other()))


def test_add_refuses_a_required_platform_without_a_build(ocx: OcxRunner, tmp_path: Path) -> None:
    covered = _publish_for(ocx, tmp_path, current_platform(), _other())
    project = _locked(ocx, tmp_path, _project_toml({"covered": _plain(covered)}, [_other()]))
    hostonly = _publish_for(ocx, tmp_path, current_platform())

    _refused(ocx, project, "add", hostonly.fq, names=(hostonly.repo, _other()))


@pytest.mark.parametrize("flags", [[], ["--check"]], ids=["write", "check"])
def test_update_refuses_a_tag_that_lost_a_required_platform(
    ocx: OcxRunner, tmp_path: Path, flags: list[str]
) -> None:
    pkg = _publish_for(ocx, tmp_path, current_platform(), _other())
    project = _locked(ocx, tmp_path, _project_toml({"moving": _plain(pkg)}, [_other()]))
    body, _ = fetch_manifest_raw(ocx.registry, pkg.repo, pkg.tag)
    index = json.loads(body)
    index["manifests"] = [
        m for m in index["manifests"]
        if f"{m['platform']['os']}/{m['platform']['architecture']}" == current_platform()
    ]
    assert len(index["manifests"]) == 1, body
    put_manifest(ocx.registry, pkg.repo, pkg.tag, json.dumps(index).encode(), index["mediaType"])

    _refused(ocx, project, "update", *flags, names=("moving", _other()))


@pytest.mark.parametrize("flags", [[], ["--check"]], ids=["write", "check"])
def test_upgrade_refuses_a_release_that_lost_a_required_platform(
    ocx: OcxRunner, tmp_path: Path, flags: list[str]
) -> None:
    pkg = _publish_for(ocx, tmp_path, current_platform(), _other())
    project = _locked(ocx, tmp_path, _project_toml({"released": _plain(pkg)}, [_other()]))
    _publish_for(ocx, tmp_path, current_platform(), repo=pkg.repo, tag="1.1.0")

    _refused(ocx, project, "upgrade", *flags, names=("released", _other()))


def test_add_refuses_while_an_unselected_group_has_a_gap(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _gapped_project(ocx, tmp_path, "group.ci.tools")
    covered = _publish_for(ocx, tmp_path, current_platform(), _other())

    _refused(ocx, project, "add", covered.fq, names=("gappy", _other()))


def test_remove_of_the_tool_with_the_gap_succeeds(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _gapped_project(ocx, tmp_path)

    _succeeds(ocx, project, "remove", "gappy")

    assert 'name = "gappy"' not in _read_lock_text(project)
    _succeeds(ocx, project, "--offline", "lock", "--check")


@pytest.mark.parametrize(("required", "refused"), [("linux/arm64", True), ("darwin/arm64", False)])
def test_a_tools_list_narrows_the_required_platforms(
    ocx: OcxRunner, tmp_path: Path, required: str, refused: bool
) -> None:
    pkg = _publish_for(ocx, tmp_path, "linux/amd64")
    tools = {"linuxtool": _listed(pkg, "linux")}
    project = _locked(ocx, tmp_path, _project_toml(tools))
    write_ocx_toml(project, _project_toml(tools, [required]))

    if refused:
        _refused(ocx, project, "lock", "--no-pull", names=("linuxtool", required))
    else:
        _succeeds(ocx, project, "lock", "--no-pull")


def test_an_any_build_covers_every_required_platform(ocx: OcxRunner, tmp_path: Path) -> None:
    pkg = _publish_for(ocx, tmp_path, "any")
    required = ["linux/amd64+libc.glibc", "linux/arm64", "darwin/arm64", "windows/amd64"]

    _locked(ocx, tmp_path, _project_toml({"anywhere": _plain(pkg)}, required))


def test_a_required_value_without_the_builds_libc_is_refused_with_a_hint(ocx: OcxRunner, tmp_path: Path) -> None:
    pkg = _publish_for(ocx, tmp_path, "linux/amd64+libc.glibc")
    project = _locked(ocx, tmp_path, _project_toml({"libctool": _plain(pkg)}))
    write_ocx_toml(project, _project_toml({"libctool": _plain(pkg)}, ["linux/amd64"]))

    _refused(ocx, project, "lock", "--no-pull", names=("libctool", "linux/amd64+libc.glibc"))


def test_lock_check_reports_edits_of_either_list_but_not_their_order(ocx: OcxRunner, tmp_path: Path) -> None:
    pkg = _publish_for(ocx, tmp_path, current_platform(), _other())
    host_os, other_os = (value.split("/")[0] for value in (current_platform(), _other()))
    required = [current_platform(), _other()]
    values = [host_os, "windows"]
    project = _locked(ocx, tmp_path, _project_toml({"checked": _listed(pkg, *values)}, required))

    def check(tool_values: list[str], required_values: list[str]) -> int:
        write_ocx_toml(project, _project_toml({"checked": _listed(pkg, *tool_values)}, required_values))
        return run_in(ocx, project, "--offline", "lock", "--check").returncode

    assert check(values, required) == EXIT_SUCCESS
    assert check(values[::-1], [*required[::-1], required[0]]) == EXIT_SUCCESS, "order and duplicates"
    assert check([*values, other_os], required) == EXIT_STALE, "tool list edited"
    assert check(values, required[:1]) == EXIT_STALE, "required-platforms edited"


def test_lock_check_refuses_a_gap_behind_a_matching_hash_offline(ocx: OcxRunner, tmp_path: Path) -> None:
    project = _gapped_project(ocx, tmp_path)

    _refused(ocx, project, "--offline", "lock", "--check", names=("gappy", _other()))


def test_adding_a_platforms_list_changes_only_the_declaration_hash(ocx: OcxRunner, tmp_path: Path) -> None:
    pkg = _publish_for(ocx, tmp_path, current_platform(), _other())
    project = _locked(ocx, tmp_path, _project_toml({"filtered": _plain(pkg)}))
    before = _read_lock_text(project).splitlines()
    # The list excludes the other platform, whose recorded digest has to stay all the same.
    write_ocx_toml(project, _project_toml({"filtered": _listed(pkg, current_platform())}))

    _succeeds(ocx, project, "lock", "--no-pull")

    after = _read_lock_text(project).splitlines()
    assert len(after) == len(before), after
    changed = [new.split("=")[0].strip() for old, new in zip(before, after, strict=True) if old != new]
    assert changed == ["declaration_hash"], changed
