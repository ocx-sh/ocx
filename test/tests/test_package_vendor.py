# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `ocx package vendor` (identifier tier), written from the design contracts.

Counterparts of `test_vendor.py` for a selection given as package identifiers
instead of a project. Every case traces to a contract (C-xxx) or verification
row (V-xx) of the vendor design, and a check that reports "fine" carries its
control: the same check shown failing on a deliberately bad input.
"""

from __future__ import annotations

import hashlib
import json
import os
import shlex
import stat
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

from src import conformance
from src.helpers import make_package
from src.registry import fetch_manifest_digest, fetch_platform_manifest_digest
from src.runner import OcxRunner, PackageInfo, current_platform
from src.vendor_fixtures import (
    VENDOR_TOKEN,
    assert_short_layout,
    both_links_package,
    cmake_with_ccache,
    env_template_package,
    foreign_platform_package,
    host_bins,
    launch_named_package,
    layer_digests,
    record_requests,
    reserved_segment_package,
    wasm_file_package,
)

pytestmark = pytest.mark.command("package_vendor")

EXIT_USAGE = 64
EXIT_DATA = 65
EXIT_NOT_FOUND = 79

HOST = ("-p", current_platform())
# The platform `multi_platform_package` publishes on every host: HOST has no leaf on Windows or macOS.
PUBLISHED = ("-p", "linux/amd64")
posix_only = pytest.mark.skipif(sys.platform == "win32", reason="POSIX symlinks")


def _pvendor(
    ocx: OcxRunner,
    out: Path | None,
    *args: str,
    env: dict[str, str] | None = None,
    check: bool = True,
    cwd: Path | None = None,
    root: tuple[str, ...] = (),
) -> subprocess.CompletedProcess[str]:
    """Run `ocx [root] package vendor [-o out] <args>`; `args` carry flags and identifiers."""
    output = ["-o", str(out)] if out is not None else []
    argv = [
        str(ocx.binary),
        "--format",
        "json",
        *root,
        "package",
        "vendor",
        *output,
        *args,
    ]
    result = subprocess.run(
        argv,
        cwd=cwd or ocx.ocx_home,
        capture_output=True,
        encoding="utf-8",
        env={**ocx.env, **(env or {})},
        stdin=subprocess.DEVNULL,
        check=False,
    )
    conformance.observe(argv[1:], result.stdout, result.returncode)
    if check and result.returncode != 0:
        raise AssertionError(
            f"{shlex.join(argv[3:])} failed (rc={result.returncode})\nstderr: {result.stderr.strip()}"
        )
    return result


def _manifest(out: Path) -> dict[str, Any]:
    return json.loads((out / "manifest.json").read_text(encoding="utf-8"))


def _detail(result: subprocess.CompletedProcess[str]) -> str:
    return json.loads(result.stdout)["error"]["detail"]


def _snapshot(root: Path) -> dict[str, bytes | None]:
    """Every node under `root` (symlinks not followed): path -> bytes, `None` for a directory."""
    nodes: dict[str, bytes | None] = {}
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root).as_posix()
        if path.is_symlink():
            nodes[rel] = b"-> " + os.readlink(path).encode()
        else:
            nodes[rel] = None if path.is_dir() else path.read_bytes()
    return nodes


def _launchers(manifest: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {row["name"]: row for row in manifest["vendor"]["launchers"]}


def _vendor_package(manifest: dict[str, Any], repo: str) -> dict[str, Any]:
    """The `vendor.packages` row whose identifier names `repo`; exactly one."""
    rows = [p for p in manifest["vendor"]["packages"] if f"/{repo}:" in p["identifier"]]
    assert len(rows) == 1, [p["identifier"] for p in manifest["vendor"]["packages"]]
    return rows[0]


def _without_schema_version(document: dict[str, Any]) -> dict[str, Any]:
    stripped = dict(document)
    stripped.pop("schema_version")
    return stripped


def _inspect(ocx: OcxRunner, platform: str, *identifiers: str) -> dict[str, Any]:
    """`ocx package inspect --resolve --closure` for the same selection a vendor run takes."""
    result = ocx.run(
        "package", "inspect", "--resolve", "--closure", "-p", platform, *identifiers
    )
    return json.loads(result.stdout)


def _publish(
    ocx: OcxRunner, repo: str, tmp_path: Path, name: str, **kwargs: Any
) -> PackageInfo:
    kwargs["bins"] = host_bins(kwargs.get("bins"))
    return make_package(ocx, repo, "1.0.0", tmp_path / name, **kwargs)


# ---------------------------------------------------------------------------
# Happy path (smoke)
# ---------------------------------------------------------------------------


@pytest.mark.smoke
def test_package_vendor_writes_manifest_content_and_launchers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    out = tmp_path / "out"

    result = _pvendor(ocx, out, *HOST, pkg.fq)

    report = json.loads(result.stdout)
    assert report["output_path"] == str(out)
    assert report["manifest_path"] == str(out / "manifest.json")
    manifest = _manifest(out)
    assert manifest["schema_version"] == 1
    launcher = _launchers(manifest)["hello"]
    assert (out / launcher["launcher_path"]).is_file()
    assert launcher["record_path"] == "l/hello.launch"
    assert (out / launcher["record_path"]).is_file()
    (package,) = manifest["vendor"]["packages"]
    assert (out / package["content_dir"]).is_dir()
    assert {p.name for p in out.iterdir()} == {"manifest.json", "l", "p"}
    assert_short_layout(out, manifest)


# ---------------------------------------------------------------------------
# Names ocx never writes (vendor half)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "segment",
    ["_ocx_reserved", "_OCX_Reserved", "not_ocx_reserved"],
    ids=["exact", "ascii_case_folded", "control_substring"],
)
def test_package_path_segment_ocx_reserved_now_vendors(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, segment: str
) -> None:
    pkg = reserved_segment_package(ocx, unique_repo, tmp_path / "pkg", segment)
    out = tmp_path / "out"

    _pvendor(ocx, out, *HOST, pkg.fq)

    manifest = _manifest(out)
    assert_short_layout(out, manifest)
    content = out / _vendor_package(manifest, unique_repo)["content_dir"]
    assert (content / segment / "data").read_text(encoding="utf-8") == "payload\n"


@pytest.mark.parametrize(
    "name",
    ["x.launch", "x.LAUNCH", "x.launcher"],
    ids=["tool", "tool_case_folded", "control_other_suffix"],
)
def test_package_vendor_refuses_a_tool_name_ending_in_launch_with_65(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, name: str
) -> None:
    pkg = launch_named_package(ocx, unique_repo, tmp_path / "pkg", name)
    out = tmp_path / "out"

    result = _pvendor(ocx, out, *HOST, pkg.fq, check=False)

    if name == "x.launcher":
        assert result.returncode == 0, result.stderr
        assert_short_layout(out, _manifest(out))
        return
    assert result.returncode == EXIT_DATA, result.stderr
    assert _detail(result) == "vendor_path_unrepresentable"
    assert not out.exists(), "a refused run leaves no directory"


# ---------------------------------------------------------------------------
# No `-o`, no identifier
# ---------------------------------------------------------------------------


def test_package_vendor_without_output_exits_usage_and_writes_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # The control (the same call with `-o` writes) is the smoke case above.
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    workdir = tmp_path / "work"
    workdir.mkdir()

    result = _pvendor(ocx, None, *HOST, pkg.fq, check=False, cwd=workdir)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert _snapshot(workdir) == {}
    assert not (tmp_path / "out").exists()


def test_package_vendor_without_identifier_exits_usage_and_writes_nothing(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    out = tmp_path / "out"

    result = _pvendor(ocx, out, *HOST, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert not out.exists()


# ---------------------------------------------------------------------------
# The target must be absent or empty
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("state", ["control_empty_dir", "non_empty_dir"])
def test_package_vendor_refuses_non_empty_target_before_any_request(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, state: str
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    out = tmp_path / "out"
    out.mkdir()
    if state == "non_empty_dir":
        (out / "keep.txt").write_text("user data", encoding="utf-8")
    before = _snapshot(out)

    with record_requests() as recorder:
        result = _pvendor(ocx, out, *HOST, pkg.fq, env=recorder.env, check=False)

    if state == "control_empty_dir":
        assert result.returncode == 0, result.stderr
        return
    assert result.returncode == EXIT_USAGE, result.stderr
    assert _detail(result) == "vendor_output_not_empty"
    assert _snapshot(out) == before
    assert recorder.paths() == [], "the refusal must precede any network request"


# ---------------------------------------------------------------------------
# --manifest-only
# ---------------------------------------------------------------------------


def test_package_manifest_only_fetches_no_layer_and_equals_the_inspect_report(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["tool"])
    layers = set(layer_digests(ocx.registry, unique_repo, "1.0.0", pkg.platform))
    assert layers
    # Warm the local index: a cold resolution omits the index descriptor's size, a warm one reports it,
    # so the two reports below only compare like with like once both resolve warm.
    _inspect(ocx, pkg.platform, pkg.fq)

    with record_requests() as recorder:
        _pvendor(
            ocx, tmp_path / "m", "--manifest-only", *HOST, pkg.fq, env=recorder.env
        )
    assert not layers & set(recorder.blob_get_digests()), (
        "manifest-only fetched a layer"
    )
    assert sorted(p.name for p in (tmp_path / "m").iterdir()) == ["manifest.json"]
    manifest_only = _manifest(tmp_path / "m")
    assert "vendor" not in manifest_only

    report = _inspect(ocx, pkg.platform, pkg.fq)
    assert report["schema_version"] == 2 and manifest_only["schema_version"] == 1
    assert _without_schema_version(manifest_only) == _without_schema_version(report)

    with record_requests() as recorder:
        _pvendor(ocx, tmp_path / "f", *HOST, pkg.fq, env=recorder.env)
    # Control: the full run's log does hold the layer GETs the check looks for.
    assert layers <= set(recorder.blob_get_digests())
    full = _manifest(tmp_path / "f")
    assert "vendor" in full
    assert {k: v for k, v in full.items() if k != "vendor"} == manifest_only

    # Control: another selection breaks the equality.
    other = _publish(ocx, f"{unique_repo}_renamed", tmp_path, "other", bins=["renamed"])
    assert _without_schema_version(
        _inspect(ocx, other.platform, other.fq)
    ) != _without_schema_version(report)


@pytest.mark.parametrize(
    "flags",
    [
        ["--link-mode", "copy"],
        ["--symlink-mode", "skip"],
        ["--hardlink-mode", "copy"],
    ],
    ids=["link_mode", "symlink_mode", "hardlink_mode"],
)
def test_package_manifest_only_with_a_link_flag_is_a_usage_error(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, flags: list[str]
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    out = tmp_path / "out"

    result = _pvendor(ocx, out, "--manifest-only", *flags, *HOST, pkg.fq, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert not out.exists()
    # Control: the flag alone, without --manifest-only, is accepted.
    _pvendor(ocx, tmp_path / "ok", *flags, *HOST, pkg.fq)


# ---------------------------------------------------------------------------
# An identifier brings its closure
# ---------------------------------------------------------------------------


def test_package_vendor_brings_dependency_closure_and_the_dependency_path(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    cmake, ccache = cmake_with_ccache(ocx, unique_repo, tmp_path)
    out = tmp_path / "out"
    _pvendor(ocx, out, *HOST, cmake.fq)

    manifest = _manifest(out)
    assert len(manifest["vendor"]["packages"]) == 2
    ccache_package = _vendor_package(manifest, ccache.repo)
    # The composed environment lives in the launch record, vendor-relative: the dependency's PATH row
    # is declared by the dependency and the record locates that package under its own directory.
    record = json.loads(
        (out / _launchers(manifest)["cmake"]["record_path"]).read_text(encoding="utf-8")
    )
    path_rows = [
        row
        for row in record["env"]
        if row["key"] == "PATH" and row["package"] == ccache_package["pinned_identifier"]
    ]
    assert path_rows, record["env"]
    (row,) = [
        p for p in record["packages"] if p["pinned_identifier"] == ccache_package["pinned_identifier"]
    ]
    assert row["content_dir"] == ccache_package["content_dir"]

    # Control: naming ccache alone does not drag cmake in (the closure is directional).
    alone = tmp_path / "alone"
    _pvendor(ocx, alone, *HOST, ccache.fq)
    assert len(_manifest(alone)["vendor"]["packages"]) == 1


# ---------------------------------------------------------------------------
# Bad values are refused
# ---------------------------------------------------------------------------


def test_package_vendor_value_holding_the_token_text_vendors_as_ordinary_text(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # `@VENDOR_DIR@` is no longer a token, so a package may carry the text.
    pkg = env_template_package(ocx, unique_repo, tmp_path / "pkg", literal_token=True)
    out = tmp_path / "out"

    _pvendor(ocx, out, *HOST, pkg.fq)

    manifest = _manifest(out)
    assert "dir_token" not in manifest
    (package,) = manifest["packages"]
    rows = {
        row["key"]: row for row in package["closure"]["surface"]["interface"]["env"]
    }
    assert rows["TPL_BAD"]["value"] == VENDOR_TOKEN


# ---------------------------------------------------------------------------
# Link modes, and `--omit-links` gone
# ---------------------------------------------------------------------------


@posix_only
@pytest.mark.parametrize(
    ("flags", "applied", "alias", "hard_second"),
    [
        (["--link-mode", "keep"], ("keep", "keep"), "link", "shared"),
        (["--link-mode", "copy"], ("copy", "copy"), "file", "own_file"),
        (["--link-mode", "skip"], ("skip", "skip"), "absent", "absent"),
        (
            ["--symlink-mode", "skip", "--hardlink-mode", "copy"],
            ("skip", "copy"),
            "absent",
            "own_file",
        ),
        ([], ("keep", "keep"), "link", "shared"),
    ],
    ids=["keep", "copy", "skip", "symlink_skip_hardlink_copy", "default_keep"],
)
def test_package_vendor_link_modes_write_per_the_mode_and_list_both_kinds(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
    flags: list[str],
    applied: tuple[str, str],
    alias: str,
    hard_second: str,
) -> None:
    pkg = both_links_package(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"

    _pvendor(ocx, out, *flags, *HOST, pkg.fq)

    manifest = _manifest(out)
    assert manifest["vendor"]["link_modes"] == {
        "symlink": applied[0],
        "hardlink": applied[1],
    }
    package = _vendor_package(manifest, unique_repo)
    content = out / package["content_dir"]
    # Both lists are written in every mode, whatever reached the disk.
    assert sorted(
        entry["path"].removeprefix(package["content_dir"] + "/")
        for entry in package["symlinks"]
    ) == ["bin/tool-alias", "lib/current"]
    (group,) = package["hardlinks"]
    first, second = (out / path for path in sorted(group["files"]))
    assert first.is_file() and not first.is_symlink(), "the first name is written"

    link = content / "bin" / "tool-alias"
    if alias == "link":
        assert link.is_symlink() and os.readlink(link) == "tool"
    elif alias == "file":
        assert link.is_file() and not link.is_symlink()
    else:
        assert not link.exists() and not link.is_symlink()
    if hard_second == "shared":
        assert second.lstat().st_ino == first.lstat().st_ino
    elif hard_second == "own_file":
        assert second.is_file() and second.lstat().st_ino != first.lstat().st_ino
    else:
        assert not second.exists()
    assert_short_layout(out, manifest)


def test_package_vendor_omit_links_is_no_longer_a_flag(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    out = tmp_path / "out"

    result = _pvendor(ocx, out, "--omit-links", *HOST, pkg.fq, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert "omit-links" in result.stderr
    assert not out.exists()


# ---------------------------------------------------------------------------
# `-p` and a platform without a build
# ---------------------------------------------------------------------------


def test_package_vendor_platform_without_a_build_exits_79_before_any_download(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The package path selects the platform as install and pull do, so it exits as they do.

    The index answers a missing tag and a missing platform alike; only `ocx vendor`'s project path, which reads the
    lock, can tell them apart and exit 78 naming the platform.
    """
    pkg = foreign_platform_package(ocx, unique_repo, tmp_path / "win")
    missing = "linux/arm64"
    assert pkg.platform != missing
    out = tmp_path / "out"

    with record_requests() as recorder:
        result = _pvendor(
            ocx, out, "-p", missing, pkg.fq, env=recorder.env, check=False
        )

    assert result.returncode == EXIT_NOT_FOUND, result.stderr
    assert recorder.blob_get_digests() == [], "a layer was fetched before the refusal"
    assert not out.exists(), "a refused run leaves no directory"

    # Control: the platform the package does ship vendors.
    named = tmp_path / "named"
    _pvendor(ocx, named, "--manifest-only", "-p", pkg.platform, pkg.fq)
    assert _manifest(named)["platform"]["os"] == pkg.platform.split("/")[0]


# ---------------------------------------------------------------------------
# A platform with no launcher blob vendors without one
# ---------------------------------------------------------------------------


def test_package_vendor_wasm_package_has_files_and_no_launcher(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    wasm_file = wasm_file_package(ocx, unique_repo, tmp_path / "file")
    # Literal `tool`, not `host_bins`: a wasm leaf is never `.exe`, on any host.
    wasm_tool = make_package(
        ocx,
        f"{unique_repo}_tool",
        "1.0.0",
        tmp_path / "tool",
        bins=["tool"],
        binaries=["tool"],
        platform="wasip1/wasm",
    )
    out = tmp_path / "out"

    _pvendor(ocx, out, "-p", "wasip1/wasm", wasm_file.fq, wasm_tool.fq)

    manifest = _manifest(out)
    assert manifest["platform"]["os"] == "wasip1"
    file_package = _vendor_package(manifest, unique_repo)
    assert (
        out / file_package["content_dir"] / "share" / "tool.wasm"
    ).read_bytes() == b"\x00asm\x01\x00\x00\x00"
    assert "tool" not in _launchers(manifest)
    assert not (out / "l").exists() or list((out / "l").iterdir()) == []

    # Control: the same tool on the host platform does get a launcher.
    host_tool = _publish(ocx, f"{unique_repo}_host", tmp_path, "host", bins=["tool"])
    host_out = tmp_path / "host_out"
    _pvendor(ocx, host_out, *HOST, host_tool.fq)
    host_launcher = _launchers(_manifest(host_out))["tool"]
    assert (host_out / host_launcher["launcher_path"]).is_file()


# ---------------------------------------------------------------------------
# No per-package digest fields, a bare platform manifest, `--index`
# ---------------------------------------------------------------------------


def test_manifest_packages_carry_no_digest_or_index_digest_field(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    cmake, _ccache = cmake_with_ccache(ocx, unique_repo, tmp_path / "cm")
    out = tmp_path / "out"

    _pvendor(ocx, out, *HOST, cmake.fq)

    manifest = _manifest(out)
    # The report lists the named root; the dependency sits in its closure and in `vendor.packages`.
    assert len(manifest["packages"]) == 1
    assert len(manifest["vendor"]["packages"]) == 2
    for package in [*manifest["packages"], *manifest["vendor"]["packages"]]:
        assert "index_digest" not in package, package
        assert "pinned_digest" not in package, package
    for package in manifest["vendor"]["packages"]:
        assert package["pinned_identifier"] == f"{package['identifier']}@{package['digest']}", package
        assert "@" not in package["identifier"], package
    for package in manifest["packages"]:
        assert package["digest"].startswith("sha256:")
    # The pinned digest is the platform manifest, never the index (a lock holds no index).
    (root,) = manifest["packages"]
    index = fetch_manifest_digest(ocx.registry, cmake.repo, cmake.tag)
    assert root["digest"] != index


def test_platform_manifest_identifier_pins_the_leaf_it_names(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    leaf = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    out = tmp_path / "out"

    _pvendor(ocx, out, *HOST, f"{ocx.registry}/{pkg.repo}@{leaf}")

    manifest = _manifest(out)
    (package,) = manifest["packages"]
    assert package["digest"] == leaf
    assert "index_digest" not in package, package
    assert manifest["platform"]["os"] == current_platform().split("/")[0]
    assert "hello" in _launchers(manifest)


def test_digest_addressed_vendor_with_index_leaves_the_index_directory_byte_identical(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    leaf = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    index = tmp_path / "index"
    index.mkdir()
    (index / "sentinel.txt").write_text("keep\n", encoding="utf-8")

    def tree() -> dict[str, tuple[int, str | None]]:
        nodes: dict[str, tuple[int, str | None]] = {}
        for path in sorted(index.rglob("*")):
            info = path.lstat()
            digest = (
                None
                if stat.S_ISDIR(info.st_mode)
                else hashlib.sha256(path.read_bytes()).hexdigest()
            )
            nodes[path.relative_to(index).as_posix()] = (
                stat.S_IMODE(info.st_mode),
                digest,
            )
        return nodes

    before = tree()
    assert before, "the index fixture holds files, or the comparison proves nothing"

    _pvendor(
        ocx,
        tmp_path / "out",
        *HOST,
        f"{ocx.registry}/{pkg.repo}@{leaf}",
        root=("--index", str(index)),
    )

    assert tree() == before


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes")
def test_package_vendor_gives_read_only_layer_files_normal_modes(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    ocx.plain("package", "pull", *HOST, pkg.fq)
    stored = [p for p in ocx.ocx_home.rglob("hello") if p.parent.name == "bin"]
    assert stored, "the fixture was not installed"
    for path in stored:
        path.chmod(0o555)
    out = tmp_path / "out"

    _pvendor(ocx, out, *HOST, pkg.fq)

    content = out / _vendor_package(_manifest(out), unique_repo)["content_dir"]
    assert stat.S_IMODE((content / "bin" / "hello").stat().st_mode) == 0o755
    assert {stat.S_IMODE(p.stat().st_mode) for p in stored} == {0o555}
