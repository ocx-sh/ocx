# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors

"""Read-only packages can still be removed, upgraded to and written by choice.

The removal ways that have their own module (`clean`, `uninstall --purge`,
`exec --rm`) are proven there; this one holds the rest.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

import pytest

from src import OcxRunner, PackageInfo, current_platform
from src.helpers import make_package, rglob_no_links, walk_dirs_no_links
from src.registry import fetch_platform_manifest_digest
from src.toolchain_fixtures import remove_package_tree
from tests.test_assembly import _make_two_packages_sharing_layer
from tests.test_package_test import _make_test_package
from tests.test_read_only_packages import (
    _WARNING,
    _assert_private_copy,
    _assert_protected,
    _assert_writable,
    _entries,
    _install,
    _list_as_writable,
    _modes,
    _push,
    _run_printed,
)

pytestmark = pytest.mark.command("install", "pull", "clean", "exec", "package_test")

PreviousOcx = Callable[[str | None], OcxRunner]

_ROOT = sys.platform != "win32" and os.geteuid() == 0
# A shell, directory modes and a refused write: none of the three holds on Windows.
posix_only = pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes and shell")
refusable = pytest.mark.skipif(_ROOT, reason="root writes into read-only files")

_REPO_ROOT = Path(__file__).resolve().parents[2]
# Whole paths: the Bazel tag guard matches each literal against the declared inputs.
_REMOVAL_PAGES = (
    _REPO_ROOT / "website/src/content/docs/guides/update-ocx.mdx",
    _REPO_ROOT / "website/src/content/docs/troubleshooting/read-only-packages.mdx",
)

#: As `guides/update-ocx.mdx` and `troubleshooting/read-only-packages.mdx` print it.
REMOVE_HOME = """\
home="${OCX_HOME:-$HOME/.ocx}"
find "$home" -type d -exec chmod u+w {} + && rm -rf "$home"
"""


def _directories(root: Path) -> list[Path]:
    return [path for path in rglob_no_links(root, "*") if path.is_dir()]


@pytest.mark.smoke
@refusable
def test_installed_file_refuses_a_write(
    ocx: OcxRunner, published_package: PackageInfo
):
    content = _install(ocx, published_package.short) / "content"
    name = "hello.bat" if sys.platform == "win32" else "hello"

    with pytest.raises(PermissionError):
        (content / "bin" / name).open("a")


@pytest.mark.smoke
@pytest.mark.skipif(sys.platform != "darwin", reason="code signatures are macOS only")
def test_protected_binary_keeps_mach_o_seal(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    source = tmp_path / "signed"
    (source / "bin").mkdir(parents=True)
    shutil.copyfile("/bin/ls", source / "bin" / "tool")
    (source / "bin" / "tool").chmod(0o755)
    metadata = tmp_path / "metadata.json"
    metadata.write_text(json.dumps({"type": "bundle", "version": 1, "env": []}))
    bundle = tmp_path / "signed.tar.gz"
    ocx.plain(
        "package", "create", "-m", str(metadata), "-o", str(bundle),
        "-p", current_platform(), str(source),
    )
    _push(ocx, f"{unique_repo}:1.0.0", metadata, [str(bundle)])

    tool = _install(ocx, f"{unique_repo}:1.0.0") / "content" / "bin" / "tool"

    assert stat.S_IMODE(tool.stat().st_mode) == 0o555
    subprocess.run(["codesign", "--verify", str(tool)], check=True)


def test_repeated_pull_removes_what_a_failed_one_left(
    ocx: OcxRunner, published_package: PackageInfo
):
    digest = fetch_platform_manifest_digest(
        ocx.registry,
        published_package.repo,
        published_package.tag,
        platform=current_platform(),
    )
    # The staging directory `TempStore::path` derives for this package.
    name = hashlib.sha256(f"{ocx.registry}\0{digest}".encode()).hexdigest()[:32]
    staging = ocx.ocx_home / "temp" / name
    leftover = staging / "content" / "bin"
    leftover.mkdir(parents=True)
    (leftover / "leftover").write_text("half a package")
    for path in (leftover / "leftover", leftover, leftover.parent):
        path.chmod(stat.S_IMODE(path.stat().st_mode) & ~0o222)

    root = _install(ocx, published_package.short)

    assert not staging.exists()
    assert not list(rglob_no_links(root, "leftover"))
    _assert_protected(root / "content")


# ---------------------------------------------------------------------------
# `ocx package test`
# ---------------------------------------------------------------------------


def _package_test(
    ocx: OcxRunner, bundle: Path, metadata: Path, short: str, *flags: str, command: list[str]
) -> subprocess.CompletedProcess[str]:
    return ocx.plain(
        "package", "test", "-p", current_platform(), "-m", str(metadata), *flags,
        "-i", short, str(bundle), "--", *command, check=False,
    )


def _write_into_itself(repo: str) -> list[str]:
    home = repo.upper().replace("-", "_") + "_HOME"
    return ["sh", "-c", f'echo x >> "${home}/bin/hello"']


@posix_only
@refusable
@pytest.mark.parametrize("outcome", ["passed", "failed", "refused"])
def test_package_test_leaves_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, outcome: str
):
    bundle, metadata, package = _make_test_package(ocx, unique_repo, tmp_path)
    command = {
        "passed": ["hello"],
        "failed": _write_into_itself(unique_repo),
        "refused": ["no-such-command"],
    }[outcome]

    result = _package_test(ocx, bundle, metadata, package.short, command=command)

    if outcome == "refused":
        # A failure before the install would leave nothing behind too.
        assert result.returncode == 1, result.stderr
        assert "failed to run 'no-such-command'" in result.stderr, result.stderr
        assert list(rglob_no_links(ocx.ocx_home / "layers", "hello")), "nothing was installed"
    else:
        assert (result.returncode == 0) is (outcome == "passed"), result.stderr
    if outcome == "failed":
        assert "permission denied" in result.stderr.lower(), result.stderr
    assert not _directories(ocx.ocx_home / "temp" / "test")


@posix_only
@refusable
@pytest.mark.parametrize("flag", ["--keep", "--output"])
def test_package_test_kept_directory_can_be_removed(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, flag: str
):
    bundle, metadata, package = _make_test_package(ocx, unique_repo, tmp_path)
    output = tmp_path / "out"
    flags = [flag] if flag == "--keep" else [flag, str(output)]

    result = _package_test(
        ocx, bundle, metadata, package.short, *flags,
        command=_write_into_itself(unique_repo),
    )

    assert result.returncode != 0
    assert "permission denied" in result.stderr.lower(), result.stderr
    if flag == "--keep":
        output = Path(re.search(r"kept at (\S+)", result.stderr).group(1))
    (tool,) = rglob_no_links(output, "hello")
    assert not tool.stat().st_mode & 0o222, "the file is the store's, and stays read-only"
    for directory in [output, *_directories(output)]:
        _assert_writable(directory)
    shutil.rmtree(output)
    assert not output.exists()


# ---------------------------------------------------------------------------
# Links, and removing a whole home
# ---------------------------------------------------------------------------


def _outside(
    tmp_path: Path, file_mode: int = 0o440, directory_mode: int = 0o555
) -> tuple[Path, Path, Callable[[], None]]:
    """A file and a directory outside the home, and the check that both are untouched.

    Read-only by default, so that a granted write bit shows; a case that guards
    against protection needs write bits to take away.
    """
    directory = tmp_path / "outside"
    directory.mkdir()
    file = directory / "file"
    file.write_text("outside")
    file.chmod(file_mode)
    directory.chmod(directory_mode)
    before = (_modes(directory), file.read_text())

    def unchanged() -> None:
        assert (_modes(directory), file.read_text()) == before

    return file, directory, unchanged


def _plant_links(content: Path, file: Path, directory: Path) -> None:
    mode = content.stat().st_mode
    content.chmod(mode | stat.S_IWUSR)
    (content / "link-to-file").symlink_to(file)
    (content / "link-to-directory").symlink_to(directory)
    content.chmod(mode)


@posix_only
def test_protecting_a_shared_layer_follows_no_link(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    short_a, short_b, _ = _make_two_packages_sharing_layer(ocx, tmp_path, unique_repo)
    file, directory, unchanged = _outside(tmp_path, 0o640, 0o755)
    _install(ocx, short_a)
    (layer,) = [p for p in rglob_no_links(ocx.ocx_home / "layers", "content") if p.is_dir()]
    _plant_links(layer, file, directory)

    content = _install(ocx, short_b) / "content"

    assert (content / "link-to-file").is_symlink(), "the second install took the link"
    assert (content / "link-to-directory").is_symlink()
    unchanged()


@posix_only
def test_purge_follows_no_link_out_of_a_package(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
):
    file, directory, unchanged = _outside(tmp_path)
    root = _install(ocx, published_package.short)
    _plant_links(root / "content", file, directory)

    ocx.plain("package", "uninstall", "--purge", published_package.short)

    assert not root.exists()
    unchanged()


@posix_only
def test_writable_copy_keeps_a_link_as_a_link(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    short_a, short_b, _ = _make_two_packages_sharing_layer(ocx, tmp_path, unique_repo)
    file, directory, unchanged = _outside(tmp_path)
    _install(ocx, short_a)
    (layer,) = [p for p in rglob_no_links(ocx.ocx_home / "layers", "content") if p.is_dir()]
    _plant_links(layer, file, directory)
    _list_as_writable(ocx, short_b.split(":")[0])

    content = _install(ocx, short_b) / "content"

    _assert_private_copy(content)
    assert (content / "link-to-file").is_symlink()
    assert (content / "link-to-directory").is_symlink()
    unchanged()


def test_tree_walk_enters_no_junction(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    """A directory stands in for a junction, which only Windows can create."""
    (tmp_path / "real" / "below").mkdir(parents=True)
    (tmp_path / "junction" / "below").mkdir(parents=True)
    monkeypatch.setattr(os.path, "isjunction", lambda path: Path(path).name == "junction")
    changed: list[Path] = []
    real_chmod = os.chmod
    monkeypatch.setattr(os, "chmod", lambda path, mode: (changed.append(Path(path)), real_chmod(path, mode)))

    assert sorted(map(Path, walk_dirs_no_links(tmp_path))) == [
        tmp_path, tmp_path / "real", tmp_path / "real" / "below"
    ]
    remove_package_tree(tmp_path)
    assert changed and not [p for p in changed if "junction" in p.parts]


@posix_only
def test_documented_command_removes_a_home(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    for page in _REMOVAL_PAGES:
        assert REMOVE_HOME in page.read_text(encoding="utf-8"), page
    short_a, short_b, _ = _make_two_packages_sharing_layer(ocx, tmp_path, unique_repo)
    file, directory, unchanged = _outside(tmp_path)
    roots = [_install(ocx, short) for short in (short_a, short_b)]
    _plant_links(roots[0] / "content", file, directory)
    _assert_protected(roots[1] / "content")

    subprocess.run(["sh", "-ec", REMOVE_HOME], env=ocx.env, check=True)

    assert not ocx.ocx_home.exists()
    unchanged()


@posix_only
def test_documented_command_removes_only_the_link_of_a_linked_home(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
):
    content = _install(ocx, published_package.short) / "content"
    link = tmp_path / "linked-home"
    link.symlink_to(ocx.ocx_home)

    subprocess.run(["sh", "-ec", REMOVE_HOME], env={**ocx.env, "OCX_HOME": str(link)}, check=True)

    assert not link.is_symlink()
    _assert_protected(content)


# ---------------------------------------------------------------------------
# A previous release on the same home
# ---------------------------------------------------------------------------


def _previous_install(previous: OcxRunner, ocx: OcxRunner, short: str) -> Path:
    """Installs ``short`` with the previous release and returns its package root."""
    previous.plain("package", "install", "-p", current_platform(), f"{previous.registry}/{short}")
    # Asked of the new binary: the previous one prints another report shape.
    return Path(ocx.json("package", "which", short)["items"][0]["path"]).resolve()


@posix_only
def test_home_of_the_previous_release_is_used_as_it_is(
    ocx: OcxRunner, previous_ocx: PreviousOcx, unique_repo: str, tmp_path: Path
):
    """Nothing converts; a new pull protects that package and the files it shares."""
    short_a, short_b, shared = _make_two_packages_sharing_layer(ocx, tmp_path, unique_repo)
    other = make_package(ocx, f"{unique_repo}_other", "1.0.0", tmp_path)
    previous = previous_ocx(None)
    old = _previous_install(previous, ocx, short_a)
    untouched = _previous_install(previous, ocx, other.short)
    before = (_modes(old), _modes(untouched))
    _assert_writable(old / "content" / shared)

    ocx.plain("--offline", "package", "exec", other.short, "--", "hello")

    assert (_modes(old), _modes(untouched)) == before

    new = _install(ocx, short_b)

    _assert_protected(new / "content")
    assert not (old / "content" / shared).stat().st_mode & 0o222
    for path in _entries(old / "content"):
        if path.is_dir():
            _assert_writable(path)
    assert _modes(untouched) == before[1]


@posix_only
@refusable
def test_previous_clean_fails_and_the_new_one_finishes(
    ocx: OcxRunner, previous_ocx: PreviousOcx, published_package: PackageInfo
):
    """The old release cannot delete a read-only package; the new one then removes it."""
    root = _install(ocx, published_package.short)
    ocx.plain("package", "uninstall", published_package.short)
    previous = previous_ocx(None)

    failed = previous.run("clean", format=None, check=False)

    # 0.6.6, the pinned release, exits 74; 0.6.8 exits 77.
    assert failed.returncode != 0, failed.stderr
    assert "Permission denied" in failed.stderr
    assert root.exists()

    ocx.plain("clean")

    assert not root.exists()


# ---------------------------------------------------------------------------
# A tool that writes into itself
# ---------------------------------------------------------------------------


@posix_only
@refusable
def test_listed_tool_may_write_into_itself(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    package = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        bin_scripts={"hello": '#!/bin/sh\necho x >> "$(dirname "$0")/state" && echo wrote\n'},
    )
    _install(ocx, package.short)
    run = ("package", "exec", package.short, "--", "hello")

    refused = ocx.plain(*run, check=False)

    assert refused.returncode != 0
    assert "permission denied" in refused.stderr.lower(), refused.stderr

    _list_as_writable(ocx, package.repo)
    warning = ocx.run("package", "pull", package.short).stderr
    assert _WARNING in warning
    _run_printed(ocx, warning, "installed by name", tmp_path)

    assert ocx.plain(*run).stdout.strip() == "wrote"
