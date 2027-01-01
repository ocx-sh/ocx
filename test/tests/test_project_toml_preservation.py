# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for ``ocx.toml`` content preservation across mutations.

Regression net for issue #256: ``ocx add`` / ``ocx remove`` re-serialized the
parsed config over the whole file, which discarded every comment (including the
``#:schema`` directive ``ocx init`` writes), reordered the bindings
alphabetically, and materialized empty ``[group]`` / ``[package]`` tables.

The contract these tests pin: a mutation touches only the key it mutates;
everything else in the file comes back byte-for-byte.
"""
from __future__ import annotations

import difflib
import os
import tomllib
from pathlib import Path
from uuid import uuid4

import pytest

from src.helpers import PackageInfo, make_package
from src.runner import OcxRunner, current_platform
from src.toolchain_fixtures import run_in

EXIT_SUCCESS = 0

SCHEMA_DIRECTIVE = "#:schema https://ocx.sh/schemas/project/v1.json"


def _project(tmp_path: Path, body: str) -> Path:
    project_dir = tmp_path / "proj"
    project_dir.mkdir(exist_ok=True)
    (project_dir / "ocx.toml").write_text(body)
    return project_dir


def _publish(
    ocx: OcxRunner, tmp_path: Path, suffix: str, *, cascade: bool = False
) -> PackageInfo:
    """Publish a throwaway package whose repo name carries ``suffix``.

    ``cascade`` also publishes the ``latest`` tag, which a *bare* binding
    (registry/repo with no tag) needs: the config loader injects ``:latest``
    onto a tagless value, so resolution looks that tag up for real.
    """
    repo = f"t_{uuid4().hex[:8]}_{suffix}"
    return make_package(ocx, repo, "1.0.0", tmp_path, cascade=cascade)


def _assert_contains_all(content: str, fragments: list[str], context: str) -> None:
    missing = [fragment for fragment in fragments if fragment not in content]
    assert not missing, f"{context} lost {missing!r}; got:\n{content}"


@pytest.mark.skipif(os.name == "nt", reason="Unix file modes; Windows uses inherited ACLs")
def test_add_preserves_the_manifest_file_mode(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A ``0644`` ``ocx.toml`` is still ``0644`` after ``ocx add``.

    The manifest is published by rename, so the replacement gets whatever mode
    it is created with rather than the one the file had. ``ocx.toml`` is a
    VCS-committed, group-readable declaration; publishing it through the
    credential-file helper (``0600``) would make every project manifest
    owner-only on the first mutation, silently.
    """
    added = _publish(ocx, tmp_path, "mode")
    project_dir = _project(tmp_path, "[tools]\n")
    manifest = project_dir / "ocx.toml"
    manifest.chmod(0o644)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, f"add failed: {result.stderr}"

    mode = manifest.stat().st_mode & 0o777
    assert mode == 0o644, f"ocx.toml must still be 0644 after a mutation; got {mode:o}"


def test_add_preserves_comments_and_schema_directive(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Every comment survives ``ocx add`` — the ``#:schema`` directive on the
    first line (the taplo editor hook) as much as a trailing note on a binding.
    """
    kept = _publish(ocx, tmp_path, "keep")
    added = _publish(ocx, tmp_path, "add")

    body = (
        f"{SCHEMA_DIRECTIVE}\n"
        "# OCX project toolchain\n"
        "\n"
        "[tools]\n"
        "# pinned deliberately, do not bump\n"
        f'{kept.repo} = "{kept.fq}"  # trailing note\n'
    )
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        f"the #:schema directive must remain the first line; got:\n{content}"
    )
    _assert_contains_all(
        content,
        [
            "# OCX project toolchain",
            "# pinned deliberately, do not bump",
            "# trailing note",
            added.repo,
        ],
        "ocx add",
    )


def test_add_inserts_exactly_one_line(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx add`` is an insertion, not a rewrite: the diff against the
    pre-mutation file is exactly one added line and no removed line."""
    kept = _publish(ocx, tmp_path, "diffkeep")
    added = _publish(ocx, tmp_path, "diffadd")

    body = (
        f"{SCHEMA_DIRECTIVE}\n"
        "\n"
        "[tools]\n"
        f'{kept.repo} = "{kept.fq}"\n'
    )
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    after = (project_dir / "ocx.toml").read_text()
    diff = list(
        difflib.unified_diff(
            body.splitlines(), after.splitlines(), lineterm="", n=0
        )
    )
    added_lines = [line for line in diff if line.startswith("+") and not line.startswith("+++")]
    removed_lines = [line for line in diff if line.startswith("-") and not line.startswith("---")]

    assert len(added_lines) == 1, "expected exactly one added line; diff:\n" + "\n".join(diff)
    assert added.repo in added_lines[0], (
        f"the added line must be the new binding; got {added_lines[0]!r}"
    )
    assert removed_lines == [], "ocx add must remove nothing; diff:\n" + "\n".join(diff)


def test_add_emits_no_empty_group_or_package_tables(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A default-group add never materializes the empty ``[group]`` /
    ``[package]`` headers the struct rewrite used to emit."""
    added = _publish(ocx, tmp_path, "notables")
    project_dir = _project(tmp_path, "[tools]\n")

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert added.repo in content, (
        f"the new binding must actually land in the file; got:\n{content}"
    )
    lines = content.splitlines()
    assert "[group]" not in lines, f"empty [group] table must not appear; got:\n{lines}"
    assert "[package]" not in lines, f"empty [package] table must not appear; got:\n{lines}"


def test_add_preserves_declaration_order(ocx: OcxRunner, tmp_path: Path) -> None:
    """Existing bindings keep the order the user wrote them in, and the new
    binding is appended last — not sorted into place."""
    short = uuid4().hex[:8]
    zeta = make_package(ocx, f"t_{short}_zeta", "1.0.0", tmp_path, cascade=False)
    alpha = make_package(ocx, f"t_{short}_alpha", "1.0.0", tmp_path, cascade=False)
    added = _publish(ocx, tmp_path, "ordered")

    body = (
        "[tools]\n"
        f'{zeta.repo} = "{zeta.fq}"\n'
        f'{alpha.repo} = "{alpha.fq}"\n'
    )
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert content.index(zeta.repo) < content.index(alpha.repo), (
        f"declaration order must survive the mutation; got:\n{content}"
    )
    assert content.index(added.repo) > content.index(alpha.repo), (
        f"a new binding is appended, not sorted in; got:\n{content}"
    )


def test_add_to_group_preserves_comments(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx add --group`` writes the group binding without disturbing the
    file's comments and without emitting a bare ``[group]`` header."""
    added = _publish(ocx, tmp_path, "grouped")

    body = f"{SCHEMA_DIRECTIVE}\n# keep me\n\n[tools]\n"
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", "--group", "ci", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add --group failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        f"the #:schema directive must remain the first line; got:\n{content}"
    )
    _assert_contains_all(content, ["# keep me", added.repo], "ocx add --group")
    assert "[group]" not in content.splitlines(), (
        f"a bare [group] header must not appear; got:\n{content}"
    )
    assert "[package]" not in content.splitlines(), (
        f"an empty [package] table must not appear; got:\n{content}"
    )


def test_add_preserves_bare_repo_binding_byte_identical(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A bare-repo binding (no tag, no digest — e.g. ``bun = "host/bun"``)
    survives an unrelated ``ocx add`` byte-identical: its leading comment,
    trailing comment, and non-default spacing all come back unchanged.

    ``parse_tool_map`` injects an implicit ``:latest`` tag onto a bare
    identifier when it loads the config into memory (so resolution always has
    an advisory tag), but the on-disk text still has no tag. The write-back
    compares `identifier.to_string()` (now carrying the injected `:latest`)
    against the raw on-disk value and sees a spurious change, so it rewrites
    the line and drops its decor even though the user's declaration did not
    change at all.
    """
    kept = _publish(ocx, tmp_path, "barekeep", cascade=True)
    added = _publish(ocx, tmp_path, "bareadd")

    bare_line = (
        f'{kept.repo}    =    "{ocx.registry}/{kept.repo}"'
        "  # bare repo, deliberately unpinned\n"
    )
    body = (
        f"{SCHEMA_DIRECTIVE}\n"
        "\n"
        "[tools]\n"
        "# deliberately unpinned, do not add a tag\n"
        f"{bare_line}"
    )
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert added.repo in content, (
        f"the new binding must actually land in the file; got:\n{content}"
    )
    assert bare_line in content, (
        "the bare binding must come back byte-identical (comment + spacing "
        f"untouched) even though it has no on-disk tag; got:\n{content}"
    )


def test_remove_preserves_surviving_comments(ocx: OcxRunner, tmp_path: Path) -> None:
    """``ocx remove`` deletes one key and leaves every other line — comments
    included — exactly as the user wrote it."""
    kept = _publish(ocx, tmp_path, "remkeep")
    dropped = _publish(ocx, tmp_path, "remdrop")

    body = (
        f"{SCHEMA_DIRECTIVE}\n"
        "# toolchain notes\n"
        "\n"
        "[tools]\n"
        f'{kept.repo} = "{kept.fq}"  # keep this one\n'
        f'{dropped.repo} = "{dropped.fq}"\n'
    )
    project_dir = _project(tmp_path, body)

    lock = run_in(ocx, project_dir, "lock")
    assert lock.returncode == EXIT_SUCCESS, f"baseline lock failed: {lock.stderr!r}"

    result = run_in(ocx, project_dir, "remove", dropped.repo)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx remove failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert dropped.repo not in content, (
        f"the removed binding must be gone; got:\n{content}"
    )
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        f"the #:schema directive must remain the first line; got:\n{content}"
    )
    _assert_contains_all(
        content, ["# toolchain notes", "# keep this one", kept.repo], "ocx remove"
    )


def test_add_then_remove_round_trips_byte_identical(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Adding a binding and removing it again returns the file to its original
    bytes — the strongest statement of "mutations touch only their own key"."""
    kept = _publish(ocx, tmp_path, "rtkeep")
    transient = _publish(ocx, tmp_path, "rttransient")

    body = (
        f"{SCHEMA_DIRECTIVE}\n"
        "# round-trip fixture\n"
        "\n"
        "[tools]\n"
        f'{kept.repo} = "{kept.fq}"\n'
    )
    project_dir = _project(tmp_path, body)

    add_result = run_in(ocx, project_dir, "add", transient.fq)
    assert add_result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={add_result.returncode}, stderr={add_result.stderr!r}"
    )
    remove_result = run_in(ocx, project_dir, "remove", transient.repo)
    assert remove_result.returncode == EXIT_SUCCESS, (
        f"ocx remove failed: rc={remove_result.returncode}, stderr={remove_result.stderr!r}"
    )

    assert (project_dir / "ocx.toml").read_text() == body, (
        "add followed by remove must restore the original bytes; got:\n"
        f"{(project_dir / 'ocx.toml').read_text()}"
    )


def test_add_preserves_env_and_package_sections(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Sections the mutation does not target — ``[env]``, ``[group.<n>.env]``,
    ``[package."<id>"]`` — come back verbatim after an unrelated add."""
    kept = _publish(ocx, tmp_path, "envkeep")
    added = _publish(ocx, tmp_path, "envadd")

    tail = (
        "[env]\n"
        'PROJECT_FLAG = "1"  # project-wide\n'
        "\n"
        "[group.ci.env]\n"
        'CI_FLAG = "yes"\n'
        "\n"
        f'[package."{ocx.registry}/{kept.repo}"]\n'
        "no-patches = true\n"
    )
    body = f"[tools]\n{kept.repo} = \"{kept.fq}\"\n\n{tail}"
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert tail in content, (
        f"the untouched [env] / [group.*.env] / [package.*] block must be preserved "
        f"verbatim; got:\n{content}"
    )
    assert added.repo in content, (
        f"the new binding must actually land in the file; got:\n{content}"
    )


def test_init_then_add_keeps_schema_directive_first(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """The file ``ocx init`` generates keeps its schema directive through the
    first ``ocx add``."""
    added = _publish(ocx, tmp_path, "initadd")

    project_dir = tmp_path / "proj"
    project_dir.mkdir(exist_ok=True)
    init_result = run_in(ocx, project_dir, "init")
    assert init_result.returncode == EXIT_SUCCESS, (
        f"ocx init failed: rc={init_result.returncode}, stderr={init_result.stderr!r}"
    )

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        f"the #:schema directive must survive the first add; got:\n{content}"
    )


def test_add_keeps_schema_directive_first_when_file_has_no_tools_table(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``ocx add`` against a comments-only file — no ``[tools]`` table
    declared yet at all — must not demote the ``#:schema`` directive off
    line 1.

    When the on-disk file has no tables, every existing comment is stored by
    the underlying TOML editor as trailing document text rather than decor
    attached to an item. Inserting the first-ever ``[tools]`` table renders
    that new item *before* the trailing text, so the comments that used to
    open the file end up appended after it instead.
    """
    added = _publish(ocx, tmp_path, "notoolsadd")

    body = f"{SCHEMA_DIRECTIVE}\n# my toolchain\n"
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert added.repo in content, (
        f"the new binding must actually land in the file; got:\n{content}"
    )
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        "the #:schema directive must stay on line 1 even when the file had no "
        f"[tools] table yet; got:\n{content}"
    )


def test_add_to_group_keeps_schema_directive_first_when_file_has_no_tools_table(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Same regression via ``ocx add --group``, which creates
    ``[group.ci.tools]`` — instead of ``[tools]`` — as the file's first
    table."""
    added = _publish(ocx, tmp_path, "notoolsgroupadd")

    body = f"{SCHEMA_DIRECTIVE}\n# my toolchain\n"
    project_dir = _project(tmp_path, body)

    result = run_in(ocx, project_dir, "add", "--group", "ci", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx add --group failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = (project_dir / "ocx.toml").read_text()
    assert added.repo in content, (
        f"the new binding must actually land in the file; got:\n{content}"
    )
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        "the #:schema directive must stay on line 1 even via --group add on a "
        f"comments-only file; got:\n{content}"
    )


def test_global_add_preserves_comments(ocx: OcxRunner, tmp_path: Path) -> None:
    """The global toolchain file gets the same treatment as a project file."""
    added = _publish(ocx, tmp_path, "globaladd")

    global_toml = Path(ocx.ocx_home) / "ocx.toml"
    body = f"{SCHEMA_DIRECTIVE}\n# global toolchain\n\n[tools]\n"
    global_toml.write_text(body)

    result = run_in(ocx, tmp_path, "--global", "add", added.fq)
    assert result.returncode == EXIT_SUCCESS, (
        f"ocx --global add failed: rc={result.returncode}, stderr={result.stderr!r}"
    )

    content = global_toml.read_text()
    assert content.splitlines()[0] == SCHEMA_DIRECTIVE, (
        f"the #:schema directive must remain the first line; got:\n{content}"
    )
    _assert_contains_all(content, ["# global toolchain", added.repo], "ocx --global add")


# ---------------------------------------------------------------------------
# A tool declared as a table with a `platforms` list
# ---------------------------------------------------------------------------


def _host_os() -> str:
    return current_platform().split("/")[0]


def _table_project(ocx: OcxRunner, tmp_path: Path, form: str) -> tuple[Path, str, PackageInfo]:
    """A locked project whose one tool, on tag ``3.28``, is an inline table or a sub-table with comments."""
    repo = f"t_{uuid4().hex[:8]}_table"
    pkg = make_package(ocx, repo, "3.28.0", tmp_path)
    package = f"{ocx.registry}/{repo}:3.28"
    if form == "inline":
        tool = (
            "[tools]\n# only where it is built\n"
            f'kept = {{ package = "{package}", platforms = ["{_host_os()}"] }}  # trailing note\n'
        )
    else:
        tool = (
            "[tools.kept]  # trailing note\n# only where it is built\n"
            f'package = "{package}"\nplatforms = ["{_host_os()}"]\n'
        )
    body = f"{SCHEMA_DIRECTIVE}\n\n{tool}"
    project_dir = _project(tmp_path, body)
    locked = run_in(ocx, project_dir, "lock")
    assert locked.returncode == EXIT_SUCCESS, f"setup: ocx lock failed:\n{locked.stderr}"
    return project_dir, body, pkg


def _run_ok(ocx: OcxRunner, project_dir: Path, *args: str) -> str:
    result = run_in(ocx, project_dir, *args)
    assert result.returncode == EXIT_SUCCESS, f"{args}: rc={result.returncode}\n{result.stderr}"
    return (project_dir / "ocx.toml").read_text()


@pytest.mark.parametrize("form", ["inline", "sub-table"])
def test_add_remove_and_update_keep_a_tool_table(ocx: OcxRunner, tmp_path: Path, form: str) -> None:
    project_dir, body, _ = _table_project(ocx, tmp_path, form)
    other = _publish(ocx, tmp_path, "other")
    table = body.removeprefix(f"{SCHEMA_DIRECTIVE}\n\n").rstrip("\n").splitlines()

    added = _run_ok(ocx, project_dir, "add", other.fq)
    _assert_contains_all(added, [*table, other.repo], "ocx add")
    removed = _run_ok(ocx, project_dir, "remove", other.repo)
    _assert_contains_all(removed, table, "ocx remove")
    assert other.repo not in removed, removed
    before_update = removed
    assert _run_ok(ocx, project_dir, "update") == before_update


@pytest.mark.parametrize("form", ["inline", "sub-table"])
def test_upgrade_changes_only_the_package_of_a_tool_table(ocx: OcxRunner, tmp_path: Path, form: str) -> None:
    project_dir, body, pkg = _table_project(ocx, tmp_path, form)
    make_package(ocx, pkg.repo, "3.29.0", tmp_path)

    upgraded = _run_ok(ocx, project_dir, "upgrade")

    assert upgraded == body.replace(f'{pkg.repo}:3.28"', f'{pkg.repo}:3.29"')


def test_remove_of_a_source_leaves_the_follower_its_list(ocx: OcxRunner, tmp_path: Path) -> None:
    """A ``from = "default"`` entry that loses its source becomes a literal table with the same list."""
    pkg = _publish(ocx, tmp_path, "source")
    project_dir = _project(
        tmp_path,
        f'[tools]\nkept = {{ package = "{pkg.fq}", platforms = ["{_host_os()}"] }}\n'
        '\n[group.ci.tools]\nkept = { from = "default" }\n',
    )
    _run_ok(ocx, project_dir, "lock")

    removed = _run_ok(ocx, project_dir, "remove", "--group", "default", "kept")

    follower = tomllib.loads(removed)["group"]["ci"]["tools"]["kept"]
    assert follower == {"package": pkg.fq, "platforms": [_host_os()]}, removed
