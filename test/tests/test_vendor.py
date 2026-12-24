# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `ocx vendor` (project tier), written from the vendor-exec alignment contracts.

Every case traces to a contract (C-xxx), decision (DE-xx) or scenario (S-xxx) of the
alignment plan. The manifest is the `ocx inspect --resolve --closure` report plus
`schema_version` and a `vendor` object. A check that reports "fine" on good input also
carries its control: the same check shown failing on a deliberately bad input.
"""

from __future__ import annotations

import hashlib
import json
import os
import shlex
import stat
import subprocess
import sys
import tarfile
from pathlib import Path
from typing import Any

import pytest

from src import conformance
from src.helpers import make_package, resolved_metadata_path
from src.runner import OcxRunner, PackageInfo, current_platform
from src.vendor_fixtures import (
    VENDOR_TOKEN,
    assert_short_layout,
    bazel_names_package,
    both_links_package,
    cmake_with_ccache,
    entrypoint_package,
    env_template_package,
    host_bins,
    launch_named_package,
    layer_digests,
    links_package,
    no_names_package,
    package_dir_of,
    record_requests,
    reserved_segment_package,
    setuid_package,
    windows_only_package,
)

pytestmark = pytest.mark.command("vendor")

EXIT_USAGE = 64
EXIT_DATA = 65
EXIT_CONFIG = 78
EXIT_NOT_FOUND = 79

HOST = ("-p", current_platform())
# The platform `multi_platform_package` publishes on every host: HOST has no leaf on Windows or macOS.
PUBLISHED = ("-p", "linux/amd64")
posix_only = pytest.mark.skipif(
    sys.platform == "win32", reason="POSIX modes, symlinks and umask"
)
# 1980-01-01T00:00:00Z, the fixed mtime of every vendored directory.
FIXED_MTIME = 315532800
PATH_ENTRY = {
    "key": "PATH",
    "type": "path",
    "value": "${installPath}/bin",
    "visibility": "public",
}


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _project(ocx: OcxRunner, root: Path, tools: dict[str, PackageInfo]) -> Path:
    """Write an `ocx.toml` declaring `tools`, lock it, return the project directory."""
    root.mkdir(parents=True)
    body = "[tools]\n" + "".join(
        f'{name} = "{pkg.fq}"\n' for name, pkg in tools.items()
    )
    (root / "ocx.toml").write_text(body, encoding="utf-8")
    _ocx(ocx, root, "lock", "--no-pull", env=None)
    return root


def _ocx(
    ocx: OcxRunner,
    cwd: Path,
    *args: str,
    env: dict[str, str] | None,
    check: bool = True,
    umask: str | None = None,
) -> subprocess.CompletedProcess[str]:
    argv = [str(ocx.binary), "--format", "json", *args]
    if umask is not None:
        argv = ["sh", "-c", f'umask {umask} && exec "$@"', "sh", *argv]
    result = subprocess.run(
        argv,
        cwd=cwd,
        capture_output=True,
        encoding="utf-8",
        env={**ocx.env, **(env or {})},
        stdin=subprocess.DEVNULL,
        check=False,
    )
    conformance.observe(["--format", "json", *args], result.stdout, result.returncode)
    if check and result.returncode != 0:
        raise AssertionError(
            f"{shlex.join(args)} failed (rc={result.returncode})\nstderr: {result.stderr.strip()}"
        )
    return result


def _vendor(
    ocx: OcxRunner,
    project: Path,
    out: Path,
    *args: str,
    env: dict[str, str] | None = None,
    check: bool = True,
    umask: str | None = None,
) -> subprocess.CompletedProcess[str]:
    return _ocx(
        ocx, project, "vendor", "-o", str(out), *args, env=env, check=check, umask=umask
    )


def _manifest(out: Path) -> dict[str, Any]:
    return json.loads((out / "manifest.json").read_text(encoding="utf-8"))


def _detail(result: subprocess.CompletedProcess[str]) -> str:
    return json.loads(result.stdout)["error"]["detail"]


def _snapshot(root: Path) -> dict[str, bytes | None]:
    """Every node under `root` (symlinks not followed): path -> bytes, `None` for a directory."""
    nodes: dict[str, bytes | None] = {}
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root).as_posix()
        # A Windows directory link is a junction, which `is_symlink` does not report.
        if path.is_symlink() or os.path.isjunction(path):
            nodes[rel] = b"-> " + os.readlink(path).encode()
        elif path.is_dir():
            nodes[rel] = None
        else:
            try:
                nodes[rel] = path.read_bytes()
            except PermissionError:
                # Windows refuses to open a reparse point whose target is gone; the node's presence is still compared.
                if sys.platform != "win32":
                    raise
                # Size and mtime keep a changed file from comparing equal to itself while it stays locked.
                stat = path.lstat()
                nodes[rel] = f"<unreadable {stat.st_size} {stat.st_mtime_ns}>".encode()
    return nodes


def _launchers(manifest: dict[str, Any]) -> dict[str, dict[str, Any]]:
    return {row["name"]: row for row in manifest["vendor"]["launchers"]}


def _vendor_package(manifest: dict[str, Any], repo: str) -> dict[str, Any]:
    """The `vendor.packages` row whose identifier names `repo`; exactly one."""
    rows = [p for p in manifest["vendor"]["packages"] if f"/{repo}:" in p["identifier"]]
    assert len(rows) == 1, (
        repo,
        [p["identifier"] for p in manifest["vendor"]["packages"]],
    )
    return rows[0]


def _without_schema_version(document: dict[str, Any]) -> dict[str, Any]:
    stripped = dict(document)
    stripped.pop("schema_version")
    return stripped


def _inspect(
    ocx: OcxRunner, project: Path, platform: str, *names: str
) -> dict[str, Any]:
    """`ocx inspect --resolve --closure` for the same selection a vendor run takes."""
    result = _ocx(
        ocx,
        project,
        "inspect",
        "--resolve",
        "--closure",
        "-p",
        platform,
        *names,
        env=None,
    )
    return json.loads(result.stdout)


def _bazel_findings(root: Path) -> list[str]:
    """Bazel files or terms outside package content and launcher bytes.

    Scans file names everywhere but package content `p/<HEX16>/c/`, and the text of the
    manifest and every `.launch` record (launchers are ocx's own blob).
    """
    terms = ("bazel", "runfiles", "workspace", "BUILD")
    names = {"BUILD", "BUILD.bazel", "WORKSPACE", "WORKSPACE.bazel", "MODULE.bazel"}
    findings: list[str] = []
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root)
        if rel.parts[0] == "p" and rel.parts[2:3] == ("c",):
            continue
        if path.name in names:
            findings.append(f"file {rel.as_posix()}")
        if path.is_file() and (
            path.name == "manifest.json" or path.suffix == ".launch"
        ):
            text = path.read_text(encoding="utf-8")
            findings += [f"{rel.as_posix()} names {t!r}" for t in terms if t in text]
    return findings


def _host_path_findings(out: Path, ocx: OcxRunner) -> list[str]:
    """Manifest and record files that spell the output directory or the ocx home."""
    texts = [out / "manifest.json", *sorted(out.rglob("*.launch"))]
    return [
        p.relative_to(out).as_posix()
        for p in texts
        if str(out) in (text := p.read_text(encoding="utf-8"))
        or str(ocx.ocx_home) in text
    ]


def _run_launcher(
    path: Path, *args: str, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[str]:
    """Run a vendored launcher with a minimal environment: `PATH` only, plus `env`."""
    return subprocess.run(
        [str(path), *args],
        capture_output=True,
        encoding="utf-8",
        env={"PATH": os.environ["PATH"], **(env or {})},
        stdin=subprocess.DEVNULL,
        check=False,
    )


def _publish_with_link_target(
    ocx: OcxRunner, repo: str, tmp_path: Path, target: str
) -> PackageInfo:
    """Publish a package whose `bin/alias` link points at `target`.

    `ocx package create` refuses an absolute or escaping link, so the bundle is
    created with a valid link and the archive is rewritten before the push: the
    shape is what another publisher's tool could have produced.
    """
    tmp_path.mkdir(parents=True)
    tree = tmp_path / "tree"
    (tree / "bin").mkdir(parents=True)
    tool = tree / "bin" / "tool"
    tool.write_text("#!/bin/sh\n", encoding="utf-8")
    tool.chmod(0o755)
    os.symlink("tool", tree / "bin" / "alias")
    metadata = tmp_path / "metadata.json"
    metadata.write_text(
        json.dumps({"type": "bundle", "version": 1, "env": [PATH_ENTRY]}),
        encoding="utf-8",
    )
    bundle = tmp_path / "bundle.tar.xz"
    plat = current_platform()
    ocx.plain(
        "package",
        "create",
        "-m",
        str(metadata),
        "-o",
        str(bundle),
        "-p",
        plat,
        str(tree),
    )
    rewritten = tmp_path / "rewritten.tar.xz"
    with tarfile.open(bundle, "r:xz") as src, tarfile.open(rewritten, "w:xz") as dst:
        patched = 0
        for member in src.getmembers():
            if member.issym() and member.name.endswith("bin/alias"):
                member.linkname = target
                patched += 1
            dst.addfile(member, src.extractfile(member) if member.isfile() else None)
    assert patched == 1, "the link to rewrite was not found in the archive"
    fq = f"{ocx.registry}/{repo}:1.0.0"
    ocx.plain(
        "package",
        "push",
        "-p",
        plat,
        "-m",
        str(resolved_metadata_path(bundle)),
        "--cascade",
        "-i",
        fq,
        str(rewritten),
    )
    ocx.plain("index", "update", repo)
    return PackageInfo(
        repo=repo,
        tag="1.0.0",
        short=f"{repo}:1.0.0",
        fq=fq,
        content_dir=tree,
        marker="",
        platform=plat,
    )


def _publish(
    ocx: OcxRunner, repo: str, tmp_path: Path, name: str, **kwargs: Any
) -> PackageInfo:
    kwargs["bins"] = host_bins(kwargs.get("bins"))
    return make_package(ocx, repo, "1.0.0", tmp_path / name, **kwargs)


# ---------------------------------------------------------------------------
# Happy path (smoke)
# ---------------------------------------------------------------------------


@pytest.mark.smoke
def test_vendor_writes_manifest_content_and_launchers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    out = tmp_path / "out"

    result = _vendor(ocx, project, out, *HOST)

    report = json.loads(result.stdout)
    assert report["output_path"] == str(out)
    assert not {"output_dir", "tool_count", "written_size"} & report.keys(), report
    assert isinstance(report["launcher_count"], int) and report["written_bytes"] > 0
    for row in report["packages"]:
        assert row["pinned_identifier"] == f"{row['identifier']}@{row['digest']}", row
    assert report["manifest_path"] == str(out / "manifest.json")
    manifest = _manifest(out)
    assert manifest["schema_version"] == 1
    launcher = _launchers(manifest)["hello"]
    assert launcher["launcher_path"] == "l/hello" + (
        ".exe" if sys.platform == "win32" else ""
    )
    assert launcher["record_path"] == "l/hello.launch"
    (package,) = manifest["vendor"]["packages"]
    assert (out / package["content_dir"]).is_dir()
    assert_short_layout(out, manifest)


# ---------------------------------------------------------------------------
# The output directory is closed over `manifest.json`, `l` and `p`
# ---------------------------------------------------------------------------


def test_closure_and_entrypoints_land_in_the_short_layout(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    cmake, _ccache = cmake_with_ccache(ocx, unique_repo, tmp_path / "cm")
    entry = entrypoint_package(ocx, f"{unique_repo}_ep", tmp_path / "ep")
    out = tmp_path / "out"

    _vendor(
        ocx,
        _project(ocx, tmp_path / "proj", {"cmake": cmake, "ep": entry}),
        out,
        *HOST,
    )

    manifest = _manifest(out)
    assert len(manifest["vendor"]["packages"]) == 3
    assert_short_layout(out, manifest)
    for package in manifest["vendor"]["packages"]:
        assert "@" not in package["identifier"], package
        assert package["pinned_identifier"].startswith(package["identifier"] + "@sha256:"), package
    (entry_package,) = [
        p for p in manifest["vendor"]["packages"] if "entrypoints_dir" in p
    ]
    short = package_dir_of(entry_package["pinned_identifier"])
    assert entry_package["entrypoints_dir"] == f"{short}/e"
    for name in ("alpha", "gamma"):
        assert (out / short / "e" / f"{name}.launch").is_file()
    exposed = _launchers(manifest)
    assert {"cmake", "alpha", "gamma"} <= set(exposed)
    assert exposed["alpha"]["record_path"] == "l/alpha.launch"

    # Control: the check turns red on a package path the previous release wrote.
    old = json.loads(json.dumps(manifest))
    old["vendor"]["packages"][0]["content_dir"] = "packages/registry/sha256/ab/content"
    with pytest.raises(AssertionError):
        assert_short_layout(out, old)
    missing = json.loads(json.dumps(manifest))
    missing["vendor"]["launchers"][0]["record_path"] = "l/absent.launch"
    with pytest.raises(AssertionError):
        assert_short_layout(out, missing)


def test_output_lists_exactly_manifest_l_and_p(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"hello": pkg}), out, *HOST)

    assert sorted(p.name for p in out.iterdir()) == ["l", "manifest.json", "p"]
    # Control: a planted fourth entry is what the check refuses.
    (out / "_ocx_reserved").mkdir()
    with pytest.raises(AssertionError):
        assert_short_layout(out, _manifest(out))


@pytest.mark.parametrize("manifest_only", [False, True], ids=["full", "manifest_only"])
def test_manifest_is_schema_version_1_and_names_no_removed_field(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, manifest_only: bool
) -> None:
    flags = ["--manifest-only"] if manifest_only else []
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"hello": pkg}), out, *flags, *HOST)

    manifest = _manifest(out)
    assert manifest["schema_version"] == 1
    assert isinstance(manifest["platform"], dict), "the platform is the OCI object"
    assert {"architecture", "os"} <= set(manifest["platform"])
    for removed in (
        "tools",
        "content",
        "dir_token",
        "vendor_id",
        "environments",
        "selections",
        "available_platforms",
        "index_lookups",
    ):
        assert removed not in manifest, removed
    assert ("vendor" in manifest) is (not manifest_only)
    assert_short_layout(out, manifest)


def test_wasm_tool_without_a_launcher_leaves_l_empty(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # `wasip1/wasm` has no launcher blob. Literal `tool`, not `host_bins`: a wasm leaf is never `.exe`.
    tool = make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "tool",
        bins=["tool"],
        binaries=["tool"],
        platform="wasip1/wasm",
    )
    out = tmp_path / "out"
    _vendor(
        ocx,
        _project(ocx, tmp_path / "proj", {"tool": tool}),
        out,
        "-p",
        "wasip1/wasm",
    )

    manifest = _manifest(out)
    assert "tool" not in _launchers(manifest)
    assert_short_layout(out, manifest)
    assert not (out / "l").exists() or list((out / "l").iterdir()) == []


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

    result = _vendor(
        ocx, _project(ocx, tmp_path / "proj", {"tool": pkg}), out, *HOST, check=False
    )

    assert result.returncode == 0, result.stderr
    manifest = _manifest(out)
    assert_short_layout(out, manifest)
    content = out / _vendor_package(manifest, unique_repo)["content_dir"]
    assert (content / segment / "data").read_text(encoding="utf-8") == "payload\n"


@pytest.mark.parametrize(
    "name",
    ["x.launch", "x.LAUNCH", "x.launcher"],
    ids=["tool", "tool_case_folded", "control_other_suffix"],
)
def test_tool_name_ending_in_launch_is_refused_with_65(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, name: str
) -> None:
    pkg = launch_named_package(ocx, unique_repo, tmp_path / "pkg", name)
    out = tmp_path / "out"

    result = _vendor(
        ocx, _project(ocx, tmp_path / "proj", {"tool": pkg}), out, *HOST, check=False
    )

    if name == "x.launcher":
        assert result.returncode == 0, result.stderr
        assert (out / _launchers(_manifest(out))[name]["record_path"]).is_file()
        return
    assert result.returncode == EXIT_DATA, result.stderr
    assert _detail(result) == "vendor_path_unrepresentable"
    assert not out.exists(), "a refused run leaves no directory"


# ---------------------------------------------------------------------------
# No `-o`; the target must be absent or empty
# ---------------------------------------------------------------------------


def test_vendor_without_output_exits_usage_and_writes_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # The control (the same call with `-o` writes) is the smoke case above.
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    before = _snapshot(project)

    result = _ocx(ocx, project, "vendor", *HOST, env=None, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert _snapshot(project) == before
    assert not (tmp_path / "out").exists()


@pytest.mark.parametrize("state", ["control_empty_dir", "non_empty_dir"])
def test_vendor_refuses_non_empty_target_before_any_request(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, state: str
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    out = tmp_path / "out"
    out.mkdir()
    if state == "non_empty_dir":
        (out / "keep.txt").write_text("user data", encoding="utf-8")
    before = _snapshot(out)

    with record_requests() as recorder:
        result = _vendor(ocx, project, out, *HOST, env=recorder.env, check=False)

    if state == "control_empty_dir":
        assert result.returncode == 0, result.stderr
        return
    assert result.returncode == EXIT_USAGE, result.stderr
    assert _detail(result) == "vendor_output_not_empty"
    assert _snapshot(out) == before
    assert recorder.paths() == [], "the refusal must precede any network request"


@posix_only
def test_vendor_refuses_symlink_as_target(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    real = tmp_path / "real"
    real.mkdir()
    link = tmp_path / "out-link"
    os.symlink(real, link)

    result = _vendor(ocx, project, link, *HOST, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert _detail(result) == "vendor_output_not_empty"
    assert list(real.iterdir()) == []
    assert link.is_symlink()


@pytest.mark.parametrize("target_exists", [False, True], ids=["absent", "empty_dir"])
def test_failed_vendor_leaves_target_as_it_was_and_no_staging(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, target_exists: bool
) -> None:
    # A name ending `.launch` is a refusal that still exists, raised after the output was chosen.
    pkg = launch_named_package(ocx, unique_repo, tmp_path / "pkg", "x.launch")
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    parent = tmp_path / "parent"
    parent.mkdir()
    out = parent / "out"
    if target_exists:
        out.mkdir()

    result = _vendor(ocx, project, out, *HOST, check=False)

    assert result.returncode == EXIT_DATA, result.stderr
    assert out.is_dir() is target_exists
    assert list(out.iterdir()) == [] if target_exists else True
    assert sorted(p.name for p in parent.iterdir()) == (
        ["out"] if target_exists else []
    )
    # Control: the retry of a good selection into the same path succeeds.
    good = _publish(ocx, f"{unique_repo}_ok", tmp_path, "good")
    _vendor(ocx, _project(ocx, tmp_path / "proj2", {"hello": good}), out, *HOST)
    assert (out / "manifest.json").is_file()
    assert [p.name for p in parent.iterdir()] == ["out"]


# ---------------------------------------------------------------------------
# `--omit-links` is gone, no alias
# ---------------------------------------------------------------------------


def test_omit_links_is_an_unknown_flag(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    out = tmp_path / "out"

    result = _vendor(ocx, project, out, "--omit-links", *HOST, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert "omit-links" in result.stderr
    assert not out.exists()


# ---------------------------------------------------------------------------
# --manifest-only is the inspect report plus `schema_version`
# ---------------------------------------------------------------------------


def test_manifest_only_fetches_no_layer_and_equals_the_inspect_report(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["tool"])
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    layers = set(layer_digests(ocx.registry, unique_repo, "1.0.0", pkg.platform))
    assert layers

    with record_requests() as recorder:
        _vendor(
            ocx, project, tmp_path / "m", "--manifest-only", *HOST, env=recorder.env
        )
    assert not layers & set(recorder.blob_get_digests()), (
        "manifest-only fetched a layer"
    )
    assert sorted(p.name for p in (tmp_path / "m").iterdir()) == ["manifest.json"]
    manifest_only = _manifest(tmp_path / "m")
    assert "vendor" not in manifest_only

    report = _inspect(ocx, project, pkg.platform)
    # The inspect report is at 2; the manifest keeps its own version.
    assert report["schema_version"] == 2
    assert manifest_only["schema_version"] == 1
    assert _without_schema_version(manifest_only) == _without_schema_version(report)

    with record_requests() as recorder:
        _vendor(ocx, project, tmp_path / "f", *HOST, env=recorder.env)
    # Control: the full run's log does hold the layer GETs the check looks for.
    assert layers <= set(recorder.blob_get_digests())
    full = _manifest(tmp_path / "f")
    assert "vendor" in full
    assert {k: v for k, v in full.items() if k != "vendor"} == manifest_only

    # Control: another selection breaks the equality.
    other = _publish(ocx, f"{unique_repo}_renamed", tmp_path, "other", bins=["renamed"])
    other_project = _project(ocx, tmp_path / "proj_other", {"tool": other})
    assert _without_schema_version(
        _inspect(ocx, other_project, other.platform)
    ) != _without_schema_version(report)


def test_manifest_only_with_a_named_tool_equals_the_inspect_report_of_that_tool(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    first = _publish(ocx, unique_repo, tmp_path, "first", bins=["first"])
    second = _publish(ocx, f"{unique_repo}_2", tmp_path, "second", bins=["second"])
    project = _project(ocx, tmp_path / "proj", {"first": first, "second": second})

    _vendor(ocx, project, tmp_path / "m", "--manifest-only", *HOST, "second")

    manifest = _manifest(tmp_path / "m")
    report = _inspect(ocx, project, first.platform, "second")
    assert _without_schema_version(manifest) == _without_schema_version(report)
    assert [p["name"] for p in manifest["packages"]] == ["second"]


@pytest.mark.parametrize(
    "flags",
    [
        ["--link-mode", "copy"],
        ["--symlink-mode", "skip"],
        ["--hardlink-mode", "copy"],
    ],
    ids=["link_mode", "symlink_mode", "hardlink_mode"],
)
def test_manifest_only_with_a_link_flag_is_a_usage_error(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, flags: list[str]
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    out = tmp_path / "out"

    result = _vendor(ocx, project, out, "--manifest-only", *flags, *HOST, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    assert not out.exists()
    # Control: the flag alone, without --manifest-only, is accepted.
    _vendor(ocx, project, tmp_path / "ok", *flags, *HOST)


# ---------------------------------------------------------------------------
# --manifest-only runs the trust checks
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "mode", [[], ["--manifest-only"]], ids=["full", "manifest_only"]
)
def test_trust_policy_refuses_in_both_modes(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, mode: list[str]
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg")
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    config = ocx.ocx_home / "config.toml"
    config.write_text(
        f'[[trust.policy]]\nscope = "{ocx.registry}/{unique_repo}"\n'
        'signers = [{ kind = "keyless", identity = "nobody@example.com",'
        ' oidc_issuer = "https://issuer.invalid" }]\n',
        encoding="utf-8",
    )

    # Both modes fail with the code `ocx package install` gives for the same policy
    # (an unsigned package under a covering rule is `no_signatures_found`, 79).
    installed = _ocx(ocx, tmp_path, "package", "install", pkg.fq, env=None, check=False)
    assert installed.returncode == EXIT_NOT_FOUND, installed.stderr
    refused = _vendor(ocx, project, tmp_path / "refused", *mode, *HOST, check=False)
    assert refused.returncode == installed.returncode, refused.stderr
    assert not (tmp_path / "refused").exists()

    # Control: with the rule removed the same vendor succeeds.
    config.unlink()
    _vendor(ocx, project, tmp_path / "allowed", *mode, *HOST)


# ---------------------------------------------------------------------------
# No Bazel file or term in what ocx writes beside package content
# ---------------------------------------------------------------------------


def test_vendor_output_carries_no_bazel_file_or_term(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # The test's own name holds "bazel", and the repository name reaches the manifest.
    pkg = bazel_names_package(
        ocx, unique_repo.replace("bazel", "neutral"), tmp_path / "pkg"
    )
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"
    _vendor(ocx, project, out, *HOST)

    assert _bazel_findings(out) == []
    # The package's own BUILD files and the case variant land in content, untouched.
    manifest = _manifest(out)
    content = out / manifest["vendor"]["packages"][0]["content_dir"]
    for name in ("BUILD.bazel", "BUILD", "pkg/build.bazel"):
        assert (content / name).is_file(), name

    # Control: a planted BUILD.bazel and a planted term are found.
    # `_tool` ships an extensionless `bin/tool`, which a Windows host gives no launcher, so `l/` may be absent.
    (out / "l").mkdir(exist_ok=True)
    (out / "l" / "BUILD.bazel").write_text("", encoding="utf-8")
    planted = dict(manifest)
    planted["note"] = "runfiles"
    (out / "manifest.json").write_text(json.dumps(planted), encoding="utf-8")
    findings = _bazel_findings(out)
    assert "file l/BUILD.bazel" in findings
    assert any("'runfiles'" in f for f in findings)


# ---------------------------------------------------------------------------
# A selection brings its closure
# ---------------------------------------------------------------------------


def test_selection_brings_its_dependency_closure(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    cmake, ccache = cmake_with_ccache(ocx, unique_repo, tmp_path)
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"cmake": cmake}), out, *HOST)

    manifest = _manifest(out)
    (root,) = manifest["packages"]
    assert len(root["closure"]["deps"]) == 1
    ccache_row = _vendor_package(manifest, ccache.repo)
    assert (out / ccache_row["content_dir"]).is_dir()
    assert len(manifest["vendor"]["packages"]) == 2

    # Control: selecting ccache alone does not drag cmake in (the closure is directional).
    alone = tmp_path / "alone"
    _vendor(ocx, _project(ocx, tmp_path / "proj2", {"ccache": ccache}), alone, *HOST)
    assert len(_manifest(alone)["vendor"]["packages"]) == 1


# ---------------------------------------------------------------------------
# Values keep the author's text; no record or manifest carries a host path
# ---------------------------------------------------------------------------


def test_manifest_and_records_name_no_host_path_and_no_vendor_id(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = env_template_package(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"tpl": pkg}), out, *HOST)

    manifest = _manifest(out)
    (package,) = manifest["packages"]
    rows = {
        row["key"]: row for row in package["closure"]["surface"]["interface"]["env"]
    }
    assert rows["TPL_HOME"]["value"] == "${installPath}"
    assert rows["TPL_DATA"]["value"] == "${installPath}/share/data"
    records = sorted(out.rglob("*.launch"))
    assert records, "no .launch record was written"
    assert _host_path_findings(out, ocx) == []
    for record in records:
        assert "vendor_id" not in json.loads(record.read_text(encoding="utf-8"))
    assert "vendor_id" not in manifest

    # Control: the scan reports a planted host path.
    planted = out / "l" / "planted.launch"
    planted.write_text(f'{{"path": "{ocx.ocx_home}"}}', encoding="utf-8")
    assert _host_path_findings(out, ocx) == [planted.relative_to(out).as_posix()]


def test_value_holding_the_token_text_vendors_as_ordinary_text(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # `@VENDOR_DIR@` is no longer a token, so a package may carry the text.
    pkg = env_template_package(ocx, unique_repo, tmp_path / "pkg", literal_token=True)
    out = tmp_path / "out"

    result = _vendor(
        ocx, _project(ocx, tmp_path / "proj", {"tpl": pkg}), out, *HOST, check=False
    )

    assert result.returncode == 0, result.stderr
    (package,) = _manifest(out)["packages"]
    rows = {
        row["key"]: row for row in package["closure"]["surface"]["interface"]["env"]
    }
    assert rows["TPL_BAD"]["value"] == VENDOR_TOKEN


# ---------------------------------------------------------------------------
# A binaries claim the content lacks vendors without a warning; the launcher exits 65
# ---------------------------------------------------------------------------

# A name no runner can have on its PATH, so the launcher cannot fall back to a host program.
ABSENT_TOOL = "nosuchtool-7f3a9c1e"


def _claims_missing_binary(ocx: OcxRunner, repo: str, tmp_path: Path) -> PackageInfo:
    """`bin/hello` exists; the `binaries` claim also lists a name no host has, which the content lacks."""
    return make_package(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        bins=host_bins(["hello"]),
        binaries=["hello", ABSENT_TOOL],
    )


def test_declared_binary_missing_from_content_vendors_without_a_warning(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _claims_missing_binary(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"

    result = _vendor(
        ocx, _project(ocx, tmp_path / "proj", {"hello": pkg}), out, *HOST, check=False
    )

    assert result.returncode == 0, result.stderr
    assert ABSENT_TOOL not in result.stderr, result.stderr
    assert "warn" not in result.stderr.lower(), result.stderr
    manifest = _manifest(out)
    assert {"hello", ABSENT_TOOL} <= set(_launchers(manifest))
    assert_short_layout(out, manifest)


@posix_only
def test_launcher_of_a_declared_binary_the_content_lacks_exits_65_naming_it(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _claims_missing_binary(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"hello": pkg}), out, *HOST)

    absent = _run_launcher(out / "l" / ABSENT_TOOL)

    assert absent.returncode == EXIT_DATA, absent.stderr
    assert [line for line in absent.stderr.splitlines() if line.strip()] != []
    assert ABSENT_TOOL in absent.stderr
    # Control: the name the content holds runs.
    present = _run_launcher(out / "l" / "hello")
    assert present.returncode == 0, present.stderr


def test_declared_binary_missing_from_content_does_not_stop_a_manifest_only_run(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _claims_missing_binary(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"

    _vendor(
        ocx,
        _project(ocx, tmp_path / "proj", {"hello": pkg}),
        out,
        "--manifest-only",
        *HOST,
    )

    assert "vendor" not in _manifest(out)


# ---------------------------------------------------------------------------
# The project `[env]` is reported, and no launcher applies it
# ---------------------------------------------------------------------------

_PROBE_SCRIPT = '#!/bin/sh\necho "PROJ_VAR=${PROJ_VAR-unset}"\n'


@posix_only
def test_project_env_is_reported_in_the_manifest_and_not_applied_by_the_launcher(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "pkg",
        bins=["probe"],
        bin_scripts={"probe": _PROBE_SCRIPT},
    )
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\nprobe = "{pkg.fq}"\n\n[env]\nPROJ_VAR = "project-value"\n',
        encoding="utf-8",
    )
    _ocx(ocx, project, "lock", "--no-pull", env=None)
    out = tmp_path / "out"

    _vendor(ocx, project, out, *HOST)

    manifest = _manifest(out)
    assert [row["key"] for row in manifest["env"]] == ["PROJ_VAR"]
    assert manifest["env"][0]["value"] == "project-value"
    # Control: `ocx inspect` reports the same row, so the manifest follows the report.
    assert _inspect(ocx, project, pkg.platform)["env"] == manifest["env"]
    ran = _run_launcher(out / "l" / "probe")
    assert ran.returncode == 0, ran.stderr
    assert ran.stdout.strip() == "PROJ_VAR=unset"
    # Control: a caller-set variable is visible, so "unset" above is the launcher's doing.
    seen = _run_launcher(out / "l" / "probe", env={"PROJ_VAR": "from-caller"})
    assert seen.stdout.strip() == "PROJ_VAR=from-caller"


# ---------------------------------------------------------------------------
# A platform without a build exits 78 before any download
# ---------------------------------------------------------------------------


def test_platform_without_a_build_exits_78_naming_it_before_any_download(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = windows_only_package(ocx, unique_repo, tmp_path / "win")
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"

    with record_requests() as recorder:
        result = _vendor(
            ocx, project, out, "-p", "linux/arm64", env=recorder.env, check=False
        )

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert "linux/arm64" in result.stderr, result.stderr
    assert recorder.blob_get_digests() == [], "a layer was fetched before the refusal"
    assert not out.exists(), "a refused run leaves no directory"

    # Control: the platform the package does ship vendors.
    _vendor(ocx, project, tmp_path / "named", "--manifest-only", "-p", pkg.platform)
    assert _manifest(tmp_path / "named")["platform"]["os"] == "windows"


# ---------------------------------------------------------------------------
# Modes and mtimes
# ---------------------------------------------------------------------------


@posix_only
def test_setuid_bit_is_cleared_and_modes_and_mtimes_are_normalised(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    setuid = setuid_package(ocx, unique_repo, tmp_path / "suid")
    normal = _publish(ocx, f"{unique_repo}_n", tmp_path, "normal", bins=["plain"])
    ocx.plain("package", "pull", *HOST, setuid.fq)
    out = tmp_path / "out"

    # `package create` and extraction both clear the bit, so set it on the installed copy:
    # without it in the source, clearing it in the output proves nothing.
    installed = [
        p
        for p in (ocx.ocx_home / "packages").rglob("tool")
        if p.parent.name == "bin" and not p.is_symlink()
    ]
    assert installed, "the setuid fixture was not installed"
    for path in installed:
        path.chmod(0o4755)
    assert all(stat.S_IMODE(p.stat().st_mode) & stat.S_ISUID for p in installed)

    _vendor(
        ocx,
        _project(ocx, tmp_path / "proj", {"suid": setuid, "plain": normal}),
        out,
        *HOST,
    )

    manifest = _manifest(out)
    tool = out / _vendor_package(manifest, unique_repo)["content_dir"] / "bin" / "tool"
    plain = (
        out
        / _vendor_package(manifest, f"{unique_repo}_n")["content_dir"]
        / "bin"
        / "plain"
    )
    assert stat.S_IMODE(tool.stat().st_mode) & 0o7022 == 0
    assert tool.stat().st_mode & stat.S_IXUSR
    # Control: a normal file keeps the mode it was archived with.
    assert stat.S_IMODE(plain.stat().st_mode) == 0o755

    dirs = [p for p in out.rglob("*") if p.is_dir() and not p.is_symlink()] + [out]
    assert dirs
    assert {stat.S_IMODE(d.stat().st_mode) for d in dirs} == {0o755}
    assert {int(d.stat().st_mtime) for d in dirs if d != out} == {FIXED_MTIME}


@posix_only
def test_read_only_layer_files_are_vendored_writable(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = both_links_package(ocx, unique_repo, tmp_path / "pkg")
    ocx.plain("package", "pull", *HOST, pkg.fq)
    modes = {"tool": 0o555, "data.txt": 0o444}
    stored = {
        p: mode for name, mode in modes.items() for p in ocx.ocx_home.rglob(name)
    }
    assert {p.name for p in stored} == set(modes), "the fixture was not installed"
    for path, mode in stored.items():
        path.chmod(mode)
    out = tmp_path / "out"

    _vendor(ocx, _project(ocx, tmp_path / "proj", {"tool": pkg}), out, *HOST)

    content = out / _vendor_package(_manifest(out), unique_repo)["content_dir"]
    for name in ("bin/tool", "bin/tool-hard"):
        assert stat.S_IMODE((content / name).stat().st_mode) == 0o755, name
    assert stat.S_IMODE((content / "lib/real/data.txt").stat().st_mode) == 0o644
    # The store keeps its own modes: nothing in the output is a link into it.
    for path, mode in stored.items():
        assert stat.S_IMODE(path.stat().st_mode) == mode, path


# ---------------------------------------------------------------------------
# Link modes
# ---------------------------------------------------------------------------

ALL_MODES = ["keep", "copy", "skip"]


def _store_inodes(ocx: OcxRunner, name: str) -> set[int]:
    """Inodes of every installed `bin/<name>` under the ocx home (packages and layers)."""
    return {
        p.lstat().st_ino
        for p in ocx.ocx_home.rglob(name)
        if p.parent.name == "bin" and not p.is_symlink()
    }


@posix_only
@pytest.mark.parametrize(
    ("flags", "applied", "alias", "dir_link", "hard_second"),
    [
        (["--link-mode", "keep"], ("keep", "keep"), "link", "link", "shared"),
        (["--link-mode", "copy"], ("copy", "copy"), "file", "dir", "own_file"),
        (["--link-mode", "skip"], ("skip", "skip"), "absent", "absent", "absent"),
        (
            ["--symlink-mode", "skip", "--hardlink-mode", "copy"],
            ("skip", "copy"),
            "absent",
            "absent",
            "own_file",
        ),
        ([], ("keep", "keep"), "link", "link", "shared"),
    ],
    ids=["keep", "copy", "skip", "symlink_skip_hardlink_copy", "default_keep"],
)
def test_link_modes_write_per_the_mode_and_the_manifest_lists_both_kinds(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
    flags: list[str],
    applied: tuple[str, str],
    alias: str,
    dir_link: str,
    hard_second: str,
) -> None:
    pkg = both_links_package(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"

    _vendor(ocx, _project(ocx, tmp_path / "proj", {"tool": pkg}), out, *flags, *HOST)

    manifest = _manifest(out)
    assert manifest["vendor"]["link_modes"] == {
        "symlink": applied[0],
        "hardlink": applied[1],
    }
    package = _vendor_package(manifest, unique_repo)
    content = out / package["content_dir"]
    # Both lists are written in every mode, so the same entries appear whatever was written to disk.
    assert sorted(
        entry["path"].removeprefix(package["content_dir"] + "/")
        for entry in package["symlinks"]
    ) == ["bin/tool-alias", "lib/current"]
    assert sorted(entry["link_target"] for entry in package["symlinks"]) == ["real", "tool"]
    (group,) = package["hardlinks"]
    names = sorted(p.removeprefix(package["content_dir"] + "/") for p in group["files"])
    assert names == ["bin/tool", "bin/tool-hard"]
    first = out / group["files"][0]
    second = out / group["files"][1]
    assert first.is_file() and not first.is_symlink(), (
        "the first name is always written"
    )

    link = content / "bin" / "tool-alias"
    if alias == "link":
        assert link.is_symlink() and os.readlink(link) == "tool"
    elif alias == "file":
        assert link.is_file() and not link.is_symlink()
        assert link.read_bytes() == (content / "bin" / "tool").read_bytes()
    else:
        assert not link.exists() and not link.is_symlink()

    dlink = content / "lib" / "current"
    if dir_link == "link":
        assert dlink.is_symlink() and os.readlink(dlink) == "real"
    elif dir_link == "dir":
        assert dlink.is_dir() and not dlink.is_symlink()
        assert (dlink / "data.txt").read_text(encoding="utf-8") == "data\n"
    else:
        assert not dlink.exists() and not dlink.is_symlink()

    if hard_second == "shared":
        assert second.lstat().st_ino == first.lstat().st_ino
    elif hard_second == "own_file":
        assert second.is_file() and second.lstat().st_ino != first.lstat().st_ino
        assert second.read_bytes() == first.read_bytes()
    else:
        assert not second.exists()
    # No output file shares an inode with the store (`layers/`, `packages/`).
    store = _store_inodes(ocx, "tool") | _store_inodes(ocx, "tool-hard")
    assert store, "the store copy was not found"
    assert first.lstat().st_ino not in store
    assert_short_layout(out, manifest)


@posix_only
@pytest.mark.parametrize("mode", ALL_MODES)
def test_dangling_symlink_is_refused_in_every_mode(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, mode: str
) -> None:
    pkg = _publish_with_link_target(ocx, unique_repo, tmp_path / "pkg", "missing")
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"

    result = _vendor(ocx, project, out, "--link-mode", mode, *HOST, check=False)

    assert result.returncode == EXIT_DATA, result.stderr
    assert _detail(result) == "vendor_path_unrepresentable"
    assert "alias" in result.stderr, "the refusal names the link"
    assert not out.exists()


# ---------------------------------------------------------------------------
# Link targets are relative and stay inside content
# ---------------------------------------------------------------------------


@posix_only
@pytest.mark.parametrize(
    "target",
    ["tool", "/etc/passwd", "../../x"],
    ids=["control_relative_inside", "absolute", "escaping"],
)
def test_link_targets_must_be_relative_and_inside_content(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, target: str
) -> None:
    pkg = _publish_with_link_target(ocx, unique_repo, tmp_path / "pkg", target)
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"

    result = _vendor(ocx, project, out, *HOST, check=False)

    if target == "tool":
        assert result.returncode == 0, result.stderr
        links = [
            entry
            for p in _manifest(out)["vendor"]["packages"]
            for entry in p["symlinks"]
        ]
        assert [entry["link_target"] for entry in links] == ["tool"]
        return
    # Install refuses such a link first, so only the exit code is the contract here.
    assert result.returncode == EXIT_DATA, result.stderr
    assert not out.exists()


@posix_only
def test_links_package_lists_relative_symlinks_with_their_targets(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = links_package(ocx, unique_repo, tmp_path / "pkg")
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"tool": pkg}), out, *HOST)

    (package,) = _manifest(out)["vendor"]["packages"]
    assert sorted(entry["link_target"] for entry in package["symlinks"]) == [
        "../lib/real/data.txt",
        "real",
        "tool",
    ]
    for entry in package["symlinks"]:
        assert entry["path"].startswith(f"{package['content_dir']}/"), entry
        assert (out / entry["path"]).is_symlink(), entry


# ---------------------------------------------------------------------------
# A package declaring no names yields no launcher
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("manifest_only", [False, True], ids=["full", "manifest_only"])
def test_package_without_declared_names_yields_no_launcher(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, manifest_only: bool
) -> None:
    flags = ["--manifest-only"] if manifest_only else []
    nonames = no_names_package(ocx, unique_repo, tmp_path / "nn")
    out = tmp_path / "out"
    _vendor(ocx, _project(ocx, tmp_path / "proj", {"nn": nonames}), out, *flags, *HOST)

    manifest = _manifest(out)
    (package,) = manifest["packages"]
    assert package["closure"]["surface"]["interface"]["binaries"] == []
    assert "NONAMES_HOME" in {
        row["key"] for row in package["closure"]["surface"]["interface"]["env"]
    }
    if not manifest_only:
        assert manifest["vendor"]["launchers"] == []

    # Control: a fixture declaring one binary yields one name and one launcher.
    declared = _publish(ocx, f"{unique_repo}_d", tmp_path, "decl", bins=["one"])
    out2 = tmp_path / "out2"
    _vendor(
        ocx, _project(ocx, tmp_path / "proj2", {"d": declared}), out2, *flags, *HOST
    )
    control = _manifest(out2)
    (control_package,) = control["packages"]
    assert [
        b["name"]
        for b in control_package["closure"]["surface"]["interface"]["binaries"]
    ] == ["one"]
    if not manifest_only:
        assert list(_launchers(control)) == ["one"]


# ---------------------------------------------------------------------------
# Stale lock
# ---------------------------------------------------------------------------


def test_stale_lock_exits_data_error_until_relocked(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    first = _publish(ocx, unique_repo, tmp_path, "first", bins=["first"])
    second = _publish(ocx, f"{unique_repo}_2", tmp_path, "second", bins=["second"])
    project = _project(ocx, tmp_path / "proj", {"first": first})
    with (project / "ocx.toml").open("a", encoding="utf-8") as handle:
        handle.write(f'second = "{second.fq}"\n')

    stale = _vendor(ocx, project, tmp_path / "stale", *HOST, check=False)
    assert stale.returncode == EXIT_DATA, stale.stderr
    assert _detail(stale) == "lock_stale"
    assert not (tmp_path / "stale").exists()

    # Control: relocking makes the same call succeed.
    _ocx(ocx, project, "lock", "--no-pull", env=None)
    _vendor(ocx, project, tmp_path / "fresh", *HOST)
    assert set(_launchers(_manifest(tmp_path / "fresh"))) == {"first", "second"}


# ---------------------------------------------------------------------------
# Manifest and record bytes are host-independent
# ---------------------------------------------------------------------------


def _tree_listing(root: Path) -> list[tuple[str, str, int, int]]:
    """Path, type, mode and mtime of every entry, links not followed.

    Directories, links and the files ocx writes carry fixed modes and the normalised mtime;
    package content keeps the archive's mtime and masked mode, equal across hosts.
    """
    rows = []
    for path in sorted(root.rglob("*")):
        st = path.lstat()
        mode, mtime = stat.S_IMODE(st.st_mode), st.st_mtime_ns
        if stat.S_ISLNK(st.st_mode):
            kind = "link"
        elif stat.S_ISDIR(st.st_mode):
            kind = "dir"
        else:
            kind = "file"
        rows.append((path.relative_to(root).as_posix(), kind, mode, mtime))
    return rows


@posix_only
def test_manifest_and_records_are_byte_identical_across_hosts(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = env_template_package(ocx, unique_repo, tmp_path / "pkg")
    project = _project(ocx, tmp_path / "proj", {"tpl": pkg})
    other_home = tmp_path / "other-home"
    other_home.mkdir()
    other_cwd = tmp_path / "elsewhere"
    other_cwd.mkdir()
    ocx.run("index", "update", unique_repo, env_overrides={"OCX_HOME": str(other_home)})

    first = tmp_path / "first"
    _vendor(ocx, project, first, *HOST, umask="022", env={"TZ": "UTC"})
    second = tmp_path / "second-out" / "nested"
    second.parent.mkdir()
    result = _ocx(
        ocx,
        other_cwd,
        "--project",
        str(project / "ocx.toml"),
        "vendor",
        "-o",
        str(second),
        *HOST,
        env={"OCX_HOME": str(other_home), "TZ": "Pacific/Auckland"},
        umask="077",
    )
    assert result.returncode == 0, result.stderr

    records = sorted(p.relative_to(first) for p in first.rglob("*.launch"))
    assert records, "no .launch record was written"
    assert sorted(p.relative_to(second) for p in second.rglob("*.launch")) == records
    for rel in [Path("manifest.json"), *records]:
        assert (first / rel).read_bytes() == (second / rel).read_bytes(), rel
    assert _tree_listing(first) == _tree_listing(second)

    # Control: a different selection does not give equal bytes.
    other = _publish(ocx, f"{unique_repo}_other", tmp_path, "other", bins=["other"])
    third = tmp_path / "third"
    _vendor(ocx, _project(ocx, tmp_path / "proj3", {"o": other}), third, *HOST)
    assert (third / "manifest.json").read_bytes() != (
        first / "manifest.json"
    ).read_bytes()


# ---------------------------------------------------------------------------
# `ocx --index DIR vendor` resolves from DIR and leaves it untouched
# ---------------------------------------------------------------------------


def _index_tree_hash(root: Path) -> dict[str, tuple[int, str | None]]:
    """Every node under `root`: relative path -> (mode, sha256 of bytes; `None` for a directory)."""
    nodes: dict[str, tuple[int, str | None]] = {}
    for path in sorted(root.rglob("*")):
        info = path.lstat()
        digest = (
            None
            if stat.S_ISDIR(info.st_mode)
            else hashlib.sha256(path.read_bytes()).hexdigest()
        )
        nodes[path.relative_to(root).as_posix()] = (stat.S_IMODE(info.st_mode), digest)
    return nodes


def _filled_index(ocx: OcxRunner, tmp_path: Path, pkg: PackageInfo) -> Path:
    index = tmp_path / "index"
    index.mkdir()
    ocx.plain("--index", str(index), "index", "update", pkg.short)
    return index


def test_vendor_with_index_writes_the_manifest_a_run_without_it_writes(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    index = _filled_index(ocx, tmp_path, pkg)

    _ocx(
        ocx,
        project,
        "--index",
        str(index),
        "vendor",
        "-o",
        str(tmp_path / "with"),
        *HOST,
        env=None,
    )
    _vendor(ocx, project, tmp_path / "without", *HOST)

    with_index = _manifest(tmp_path / "with")
    assert "index_lookups" not in with_index
    assert with_index == _manifest(tmp_path / "without")


@pytest.mark.parametrize("filled", [True, False], ids=["filled", "lacks_the_package"])
def test_vendor_with_index_leaves_the_index_directory_byte_identical(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, filled: bool
) -> None:
    pkg = _publish(ocx, unique_repo, tmp_path, "pkg", bins=["hello"])
    project = _project(ocx, tmp_path / "proj", {"hello": pkg})
    if filled:
        index = _filled_index(ocx, tmp_path, pkg)
    else:
        index = tmp_path / "index"
        index.mkdir()
        (index / "sentinel.txt").write_text("keep\n", encoding="utf-8")
    before = _index_tree_hash(index)
    assert before, "the index fixture holds files, or the comparison proves nothing"

    _ocx(
        ocx,
        project,
        "--index",
        str(index),
        "vendor",
        "-o",
        str(tmp_path / "out"),
        *HOST,
        env=None,
    )

    assert _index_tree_hash(index) == before
