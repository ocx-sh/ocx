# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors

"""Installed packages lose their write permission.

One write into an installed file would change every package that shares it.
Windows protects files only, so the directory assertions are POSIX.
"""

from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
import urllib.request
from pathlib import Path

import pytest

from src import OcxRunner, PackageInfo, current_platform
from src.helpers import (
    make_package,
    make_package_with_entrypoints,
    rglob_no_links,
    write_ocx_toml,
)
from src.registry import fetch_platform_manifest_digest
from src.toolchain_fixtures import run_in

pytestmark = pytest.mark.command("install")

_WRITE = stat.S_IWUSR | stat.S_IWGRP | stat.S_IWOTH
# Root ignores the modes, so a write attempt proves nothing there.
_POSIX = sys.platform != "win32"
_CAN_BE_REFUSED = _POSIX and os.geteuid() != 0


def _install(ocx: OcxRunner, short: str) -> Path:
    """Installs ``short`` and returns its package root."""
    result = ocx.json("package", "install", short)["items"]
    return Path(result[0]["path"]).resolve()


def _entries(root: Path) -> list[Path]:
    """``root`` and everything below it, links left out and never entered."""
    found = [root, *rglob_no_links(root, "*")]
    return [path for path in found if not (path.is_symlink() or path.is_junction())]


def _modes(root: Path) -> dict[str, int]:
    return {
        str(path.relative_to(root)): stat.S_IMODE(os.lstat(path).st_mode)
        for path in _entries(root)
    }


def _assert_protected(content: Path) -> None:
    for path in _entries(content):
        if path.is_dir() and not _POSIX:
            continue
        assert not os.lstat(path).st_mode & _WRITE, f"{path} is still writable"


def _assert_writable(path: Path) -> None:
    assert os.lstat(path).st_mode & stat.S_IWUSR, f"{path} lost its write permission"


def _write_config(ocx: OcxRunner, text: str) -> None:
    (ocx.ocx_home / "config.toml").write_text(text)


def test_installed_content_refuses_writes(
    ocx: OcxRunner, published_package: PackageInfo
):
    content = _install(ocx, published_package.short) / "content"
    tool = content / "bin" / ("hello.bat" if sys.platform == "win32" else "hello")

    _assert_protected(content)
    if _POSIX:
        assert os.access(tool, os.X_OK), "only the write bits change"
    if _CAN_BE_REFUSED:
        with pytest.raises(PermissionError):
            tool.open("a")
        with pytest.raises(PermissionError):
            (content / "bin" / "new-file").touch()


def test_paths_ocx_writes_to_stay_writable(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path)
    leaf_digest = fetch_platform_manifest_digest(
        ocx.registry, leaf.repo, leaf.tag, platform=current_platform()
    )
    package = make_package_with_entrypoints(
        ocx,
        unique_repo,
        tmp_path,
        entrypoints=["hello"],
        dependencies=[
            {"identifier": f"{ocx.registry}/{leaf.repo}:{leaf.tag}@{leaf_digest}"}
        ],
    )

    root = _install(ocx, package.short)

    _assert_protected(root / "content")
    for name in ("refs", "launchers"):
        for path in _entries(root / name):
            _assert_writable(path)
    _assert_writable(root)
    _assert_writable(root / "install.json")
    layer_directories = [
        path for path in _entries(ocx.ocx_home / "layers") if path.is_dir()
    ]
    assert any(path.name == "content" for path in layer_directories), (
        "no layer was found"
    )
    for directory in layer_directories:
        # A directory inside a layer's `content/` is the layer's own copy, never linked into a package.
        _assert_writable(directory)


def test_second_pull_changes_no_mode(ocx: OcxRunner, published_package: PackageInfo):
    root = _install(ocx, published_package.short)
    # One directory opened by hand: a pull that protects installed content again would close it.
    if _POSIX:
        os.chmod(root / "content", 0o755)
    before = _modes(root)

    result = ocx.run("package", "pull", published_package.short)

    assert _modes(root) == before
    assert "read-only" not in result.stderr


def _bundle(
    ocx: OcxRunner, tmp_path: Path, name: str, relative: str, metadata: Path
) -> Path:
    source = tmp_path / name
    (source / relative).parent.mkdir(parents=True)
    (source / relative).write_text(name)
    bundle = tmp_path / f"{name}.tar.gz"
    ocx.plain(
        "package",
        "create",
        "-m",
        str(metadata),
        "-o",
        str(bundle),
        "-p",
        current_platform(),
        str(source),
    )
    return bundle


def _push(ocx: OcxRunner, short: str, metadata: Path, layers: list[str]) -> None:
    ocx.plain(
        "package",
        "push",
        "-p",
        current_platform(),
        "-m",
        str(metadata),
        "-i",
        f"{ocx.registry}/{short}",
        *layers,
    )
    ocx.plain("index", "update", short)


def _first_layer_digest(registry: str, repo: str, tag: str) -> str:
    def manifest(reference: str) -> dict:
        request = urllib.request.Request(
            f"http://{registry}/v2/{repo}/manifests/{reference}",
            headers={
                "Accept": "application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json"
            },
        )
        with urllib.request.urlopen(request, timeout=5) as response:
            return json.loads(response.read())

    return manifest(manifest(tag)["manifests"][0]["digest"])["layers"][0]["digest"]


def test_shared_file_of_an_older_package_becomes_read_only(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    metadata = tmp_path / "metadata.json"
    metadata.write_text(json.dumps({"type": "bundle", "version": 1, "env": []}))
    old, new = f"{unique_repo}:1.0.0", f"{unique_repo}:2.0.0"
    shared = _bundle(ocx, tmp_path, "shared", "lib/shared.txt", metadata)
    _push(ocx, old, metadata, [str(shared)])
    digest = _first_layer_digest(ocx.registry, unique_repo, "1.0.0")
    added = _bundle(ocx, tmp_path, "added", "share/added.txt", metadata)
    _push(ocx, new, metadata, [f"{digest}.tar.gz", str(added)])

    # An older release installs writable, which is what the switch does.
    _write_config(ocx, "[packages]\nread_only = false\n")
    old_content = _install(ocx, old) / "content"
    _assert_writable(old_content / "lib" / "shared.txt")
    _write_config(ocx, "")

    _assert_protected(_install(ocx, new) / "content")

    assert not os.lstat(old_content / "lib" / "shared.txt").st_mode & _WRITE
    for directory in (old_content, old_content / "lib"):
        _assert_writable(directory)
    (old_content / "lib" / "added-by-a-tool").touch()


@pytest.mark.parametrize("writable", ["[]", '["acme/tool:1", "ghcr.io/acme/*"]'])
def test_read_only_false_leaves_modes_alone(
    ocx: OcxRunner, published_package: PackageInfo, writable: str
):
    _write_config(ocx, f"[packages]\nread_only = false\nwritable = {writable}\n")

    content = _install(ocx, published_package.short) / "content"

    for path in _entries(content):
        _assert_writable(path)


def _assert_private_copy(content: Path) -> None:
    """Every entry is the owner's to change, and no file has a second name."""
    for path in _entries(content):
        _assert_writable(path)
        if path.is_file():
            assert os.stat(path).st_nlink == 1, f"{path} is shared"


def test_writable_package_shares_no_inode(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path)
    leaf_digest = fetch_platform_manifest_digest(
        ocx.registry, leaf.repo, leaf.tag, platform=current_platform()
    )
    package = make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path,
        dependencies=[
            {"identifier": f"{ocx.registry}/{leaf.repo}:{leaf.tag}@{leaf_digest}"}
        ],
    )
    _write_config(
        ocx, f'[packages]\nwritable = ["{ocx.registry}/{package.repo}"]\n'
    )

    content = _install(ocx, package.short) / "content"

    _assert_private_copy(content)
    tool = content / "bin" / ("hello.bat" if sys.platform == "win32" else "hello")
    with tool.open("a") as handle:
        handle.write("\n")
    # The dependency is not listed by its own name, so it stays protected.
    _assert_protected(_install(ocx, leaf.short) / "content")


@pytest.mark.parametrize("listed_first", [True, False])
def test_first_install_decides_for_two_names_with_one_digest(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, listed_first: bool
):
    metadata = tmp_path / "metadata.json"
    metadata.write_text(json.dumps({"type": "bundle", "version": 1, "env": []}))
    bundle = _bundle(ocx, tmp_path, "tool", "lib/tool.txt", metadata)
    listed, other = f"{unique_repo}_a", f"{unique_repo}_b"
    for repo in (listed, other):
        _push(ocx, f"{repo}:1.0.0", metadata, [str(bundle)])
    _write_config(ocx, f'[packages]\nwritable = ["{ocx.registry}/{listed}"]\n')
    order = (listed, other) if listed_first else (other, listed)

    first, second = (_install(ocx, f"{repo}:1.0.0") for repo in order)

    assert first == second, "the two names must share one content"
    if listed_first:
        _assert_private_copy(first / "content")
    else:
        _assert_protected(first / "content")


def test_bad_writable_entry_fails_only_installs(
    ocx: OcxRunner, published_package: PackageInfo
):
    bad = '[packages]\nwritable = ["acme/tool:1"]\n'
    short = published_package.short

    def assert_refused(*args: str) -> None:
        result = ocx.run(*args, check=False)
        assert result.returncode == 78, result.stderr
        assert json.loads(result.stdout)["error"]["detail"] == "writable_package_invalid"

    _write_config(ocx, bad)
    ocx.plain("about")
    assert_refused("package", "install", short)
    assert not list((ocx.ocx_home / "layers").glob("**/content")), "a layer was fetched"

    _write_config(ocx, "")
    _install(ocx, short)
    _write_config(ocx, bad)

    ocx.plain("package", "exec", short, "--", "hello")
    # Present already, and still refused: a warm store must not hide the mistake.
    assert_refused("package", "pull", short)


_WARNING = "is listed in [packages] writable, but was installed before that"
_STAYS = "A package that is selected, or that another tag or package uses, stays"


def _list_as_writable(ocx: OcxRunner, repo: str, extra: str = "") -> None:
    _write_config(
        ocx, f'[packages]\n{extra}writable = ["{ocx.registry}/{repo}"]\n'
    )


def _run_printed(ocx: OcxRunner, warning: str, label: str, cwd: Path) -> None:
    """Runs the command the warning prints behind ``label``, in a shell and unchanged."""
    (line,) = [
        line.strip()
        for line in warning.splitlines()
        if line.strip().startswith(label)
    ]
    path = os.pathsep.join([str(Path(ocx.binary).parent), ocx.env["PATH"]])
    subprocess.run(
        line.removeprefix(label).strip(),
        shell=True,
        cwd=cwd,
        env={**ocx.env, "PATH": path},
        check=True,
        stdin=subprocess.DEVNULL,
    )


def test_listed_after_install_warns_and_the_command_by_name_reinstalls(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
):
    short = published_package.short
    content = _install(ocx, short) / "content"
    assert _WARNING not in ocx.run("package", "pull", short).stderr, "not listed"
    _list_as_writable(ocx, published_package.repo)

    # Twice in one command: still one warning.
    result = ocx.run("package", "pull", short, short)

    assert result.stderr.count(_WARNING) == 1, result.stderr
    assert _WARNING not in result.stdout
    _assert_protected(content)

    _run_printed(ocx, result.stderr, "installed by name", tmp_path)

    _assert_private_copy(content)
    assert _WARNING not in ocx.run("package", "pull", short).stderr


def test_hard_link_inside_a_writable_package_is_not_warned_about(
    ocx: OcxRunner, published_package: PackageInfo
):
    _list_as_writable(ocx, published_package.repo)
    content = _install(ocx, published_package.short) / "content"
    tool = content / "bin" / ("hello.bat" if sys.platform == "win32" else "hello")
    os.link(tool, content / "bin" / "second-name")

    result = ocx.run("package", "pull", published_package.short)

    assert _WARNING not in result.stderr, result.stderr


def test_listed_after_a_selected_install_is_reinstalled_after_deselect(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
):
    short = published_package.short
    ocx.plain("package", "install", "--select", short)
    content = _install(ocx, short) / "content"
    _list_as_writable(ocx, published_package.repo)

    result = ocx.run("package", "pull", short)

    assert _WARNING in result.stderr, result.stderr
    assert _STAYS in result.stderr, result.stderr
    path = os.pathsep.join([str(Path(ocx.binary).parent), ocx.env["PATH"]])
    subprocess.run(
        f"ocx package uninstall --deselect --purge {short}"
        f" && ocx package install --select {short}",
        shell=True,
        cwd=tmp_path,
        env={**ocx.env, "PATH": path},
        check=True,
        stdin=subprocess.DEVNULL,
    )
    _assert_private_copy(content)
    assert _WARNING not in ocx.run("package", "pull", short).stderr


def test_bad_writable_entry_fails_a_pull_of_deferred_tools_only(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
):
    project = tmp_path / "project"
    project.mkdir()
    write_ocx_toml(
        project, f'[tools]\ntool = "{ocx.registry}/{published_package.short}"\n'
    )
    assert run_in(ocx, project, "lock").returncode == 0
    _write_config(ocx, '[packages]\nwritable = ["acme/tool:1"]\n')

    result = run_in(ocx, project, "pull", "--lazy-mode", "always")

    assert result.returncode == 78, result.stderr


def test_listed_after_a_project_pull_warns_and_the_project_command_reinstalls(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
):
    project = tmp_path / "project"
    project.mkdir()
    write_ocx_toml(
        project, f'[tools]\ntool = "{ocx.registry}/{published_package.short}"\n'
    )
    for command in ("lock", "pull"):
        assert run_in(ocx, project, command).returncode == 0
    (content,) = rglob_no_links(ocx.ocx_home / "packages", "content")
    _list_as_writable(ocx, published_package.repo)

    result = run_in(ocx, project, "pull")

    assert result.stderr.count(_WARNING) == 1, result.stderr
    _assert_protected(content)

    _run_printed(ocx, result.stderr, "pinned by a project", project)

    _assert_private_copy(content)
    assert _WARNING not in run_in(ocx, project, "pull").stderr


def test_no_warning_without_read_only(
    ocx: OcxRunner, published_package: PackageInfo
):
    _install(ocx, published_package.short)
    _list_as_writable(ocx, published_package.repo, extra="read_only = false\n")

    result = ocx.run("package", "pull", published_package.short)

    assert _WARNING not in result.stderr
