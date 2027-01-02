# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for the blob cache and the blob-directory settings.

`--cache-dir` keeps every verified blob a pull fetched from a registry;
`--blob-dir` is read-only and searched before the network. Each cache or blob
directory here is produced by a pull (a cache has the same layout as a blob
directory) unless the scenario needs an export, which only the export-backed
tests drive.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

from src import referrer_storage
from src import registry_guard as registry_guard_mod
from src.export_dir import blob_data_files, flip_byte, run_together
from src.helpers import make_package
from src.registry import (
    fetch_manifest_raw,
    fetch_platform_manifest_digest,
    list_referrers,
    push_referrer,
    put_manifest,
)
from src.runner import OcxRunner, PackageInfo, current_platform

pytestmark = pytest.mark.command(
    "package_pull", "pull", "exec", "install", "package_export"
)


def _digest_ref(pkg: PackageInfo, registry: str) -> str:
    """The leaf platform manifest of `pkg` as a digest-pinned reference (no tag resolution)."""
    digest = fetch_platform_manifest_digest(registry, pkg.repo, pkg.tag)
    return f"{pkg.repo}@{digest}"


def _recorded_digest(data: Path) -> str:
    return (data.parent / "digest").read_text(encoding="utf-8").strip()


def _assert_every_blob_verifies(cache: Path) -> int:
    """Every `data` file hashes to the digest its sibling `digest` file names; returns how many."""
    files = blob_data_files(cache)
    assert files, f"{cache} holds no blob at all"
    for data in files:
        algorithm, hex_digest = _recorded_digest(data).split(":", 1)
        actual = hashlib.new(algorithm, data.read_bytes()).hexdigest()
        assert actual == hex_digest, f"{data} does not hash to its recorded digest"
    return len(files)


def _stray_files(cache: Path) -> list[Path]:
    """Files under `cache` that are neither a blob's `data` nor its `digest`."""
    return sorted(
        p
        for p in cache.rglob("*")
        if p.is_file()
        and p.name not in {"data", "digest", "ocx-export.json", "ocx-cache.json"}
    )


def _pull(runner: OcxRunner, *args: str) -> subprocess.CompletedProcess[str]:
    """Run `ocx --format json <args>` and hand back the result whatever its exit code."""
    return runner.run(*args, check=False)


def _package_root(result: subprocess.CompletedProcess[str], ref: str) -> Path:
    return Path(json.loads(result.stdout)["items"][0]["path"])


def _project(runner: OcxRunner, tmp_path: Path, pkg: PackageInfo) -> Path:
    """A locked project whose one tool is `pkg`."""
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\ntool = "{runner.registry}/{pkg.short}"\n', encoding="utf-8"
    )
    locked = subprocess.run(
        [str(runner.binary), "lock", "--no-pull"],
        cwd=project,
        capture_output=True,
        text=True,
        env=runner.env,
        check=False,
    )
    assert locked.returncode == 0, locked.stderr
    return project


def _run_in(
    runner: OcxRunner, cwd: Path, *args: str
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(runner.binary), *args],
        cwd=cwd,
        capture_output=True,
        text=True,
        env=runner.env,
        check=False,
    )


def _homes(
    ocx_binary: Path, registry: str, tmp_path: Path, count: int
) -> list[OcxRunner]:
    homes = []
    for index in range(count):
        home = tmp_path / f"home{index}"
        home.mkdir()
        homes.append(OcxRunner(ocx_binary, home, registry))
    return homes


def test_concurrent_pulls_share_cache(
    ocx: OcxRunner,
    ocx_binary: Path,
    registry: str,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """Ten processes fill one empty cache at once; none fails and none leaves a bad blob."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path, layers=3, size_mb=3)
    cache = tmp_path / "cache"
    cache.mkdir()
    runners = _homes(ocx_binary, registry, tmp_path, 10)

    results = run_together(
        [
            lambda r=r: _pull(
                r, "--cache-dir", str(cache), "package", "pull", pkg.short
            )
            for r in runners
        ]
    )

    failures = [r.stderr for r in results if r.returncode != 0]
    assert not failures, f"{len(failures)} of 10 concurrent pulls failed: {failures[0]}"
    _assert_every_blob_verifies(cache)
    recorded = [_recorded_digest(data) for data in blob_data_files(cache)]
    assert len(recorded) == len(set(recorded)), "a blob is in the cache twice"
    assert _stray_files(cache) == [], (
        "the cache holds files that are neither data nor digest"
    )


def test_warm_cache_zero_registry_requests(
    ocx: OcxRunner,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """A lock-pinned pull from a warm cache succeeds on a fresh home without one registry request."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    project = _project(ocx, tmp_path, pkg)
    cache = tmp_path / "cache"

    warm = _run_in(ocx, project, "--cache-dir", str(cache), "pull")
    assert warm.returncode == 0, warm.stderr
    # Manifest, config and layer: the cache holds metadata as well as layers.
    assert len(blob_data_files(cache)) >= 3

    registry_guard.deny(second_home)
    registry_guard.reset()
    cold_home = _run_in(second_home, project, "--cache-dir", str(cache), "pull")

    assert cold_home.returncode == 0, cold_home.stderr
    assert registry_guard.count == 0, registry_guard.requests
    registry_guard.allow(second_home)
    present = second_home.run(
        "--offline",
        "package",
        "which",
        f"{ocx.registry}/{_digest_ref(pkg, ocx.registry)}",
        check=False,
    )
    assert present.returncode == 0, (
        "the pull reported success but the package is not in the home"
    )


def test_missing_blob_dir_flag_is_79_env_is_skipped(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
) -> None:
    """A flag naming a missing directory refuses the command; the same path in the env is skipped with a warning."""
    pkg = published_package
    missing = tmp_path / "does-not-exist"

    flagged = _pull(ocx, "--blob-dir", str(missing), "package", "pull", pkg.short)
    assert flagged.returncode == 79, flagged.stderr
    assert json.loads(flagged.stdout)["error"]["detail"] == "blob_dir_not_found"

    via_env = ocx.run(
        "package",
        "pull",
        pkg.short,
        check=False,
        env_overlay={"OCX_BLOB_DIR": str(missing)},
    )
    assert via_env.returncode == 0, via_env.stderr
    assert str(missing) in via_env.stderr, "no warning names the skipped directory"
    assert _package_root(via_env, pkg.short).is_dir()


def test_cache_flipped_byte_is_refetched(
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A cache entry that no longer matches its digest is warned about once, removed and fetched again."""
    pkg = published_package
    ref = _digest_ref(pkg, ocx.registry)
    cache = tmp_path / "cache"
    assert _pull(ocx, "--cache-dir", str(cache), "package", "pull", ref).returncode == 0
    layer = max(blob_data_files(cache), key=lambda p: p.stat().st_size)
    damaged_digest = _recorded_digest(layer)
    flip_byte(layer)

    result = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert result.returncode == 0, result.stderr
    warnings = [
        line
        for line in result.stderr.splitlines()
        if "discarding cached blob" in line and damaged_digest in line
    ]
    assert len(warnings) == 1, result.stderr
    assert _package_root(result, ref).is_dir()
    _assert_every_blob_verifies(cache)


@pytest.mark.parametrize("command", ["pull", "export"])
def test_a_manifest_that_understates_a_layer_leaves_the_cache_entry(
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
    command: str,
) -> None:
    """The manifest is wrong, not the cached layer: the run fails, and the next one still finds the layer."""
    pkg = published_package
    ref = _digest_ref(pkg, ocx.registry)
    cache = tmp_path / "cache"
    warm = _pull(ocx, "--cache-dir", str(cache), "package", "pull", ref)
    assert warm.returncode == 0, warm.stderr
    body, _ = fetch_manifest_raw(ocx.registry, pkg.repo, ref.split("@")[1])
    manifest = json.loads(body)
    layer = manifest["layers"][0]
    (entry,) = [p for p in blob_data_files(cache) if _recorded_digest(p) == layer["digest"]]
    layer["size"] -= 1
    wrong = json.dumps(manifest).encode()
    digest = f"sha256:{hashlib.sha256(wrong).hexdigest()}"
    put_manifest(ocx.registry, pkg.repo, digest, wrong, manifest["mediaType"])
    source = f"{ocx.registry}/{pkg.repo}@{digest}"
    args = {
        "pull": [source],
        "export": ["-p", current_platform(), source, "-o", str(tmp_path / "export")],
    }[command]

    result = _pull(second_home, "--cache-dir", str(cache), "package", command, *args)

    assert result.returncode != 0, result.stderr
    assert entry.is_file(), result.stderr
    assert f"skipping cached blob {layer['digest']}" in result.stderr, result.stderr
    _assert_every_blob_verifies(cache)


def test_blob_dir_hit_is_not_copied_to_cache(
    ocx: OcxRunner,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A blob answered by a blob directory is not written into the cache as well."""
    pkg = published_package
    ref = _digest_ref(pkg, ocx.registry)
    blob_dir = tmp_path / "dir"
    cache = tmp_path / "cache"
    assert (
        _pull(ocx, "--cache-dir", str(blob_dir), "package", "pull", ref).returncode == 0
    )

    registry_guard.deny(second_home)
    registry_guard.reset()
    result = _pull(
        second_home,
        "--blob-dir",
        str(blob_dir / "blobs"),
        "--cache-dir",
        str(cache),
        "package",
        "pull",
        ref,
    )

    assert result.returncode == 0, result.stderr
    assert registry_guard.count == 0, registry_guard.requests
    assert blob_data_files(cache) == [], (
        "a blob-directory hit was copied into the cache"
    )


def test_a_warm_blob_cache_serves_a_pull_without_the_registry(
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A pull whose blobs are all in the blob cache makes no registry request."""
    pkg = published_package
    ref = _digest_ref(pkg, ocx.registry)
    cache = tmp_path / "cache"

    # The publishing home already holds the manifest, so a pull there is a home hit; a fresh home pulls from the registry.
    cold = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)
    assert cold.returncode == 0, cold.stderr

    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)
    registry_guard.deny(third_home)
    registry_guard.reset()
    warm = _pull(third_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert warm.returncode == 0, warm.stderr
    assert registry_guard.count == 0, registry_guard.requests
    assert _package_root(warm, ref).is_dir()


def test_project_tier_cache_section_is_refused(
    ocx: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A repository cannot redirect where a machine keeps blobs: a project `[cache]` never reaches the cache."""
    pkg = published_package
    project = _project(ocx, tmp_path, pkg)
    redirected = tmp_path / "redirected"

    # Control: the same project pull does fill a cache named the legitimate way.
    legit = tmp_path / "legit"
    assert _run_in(ocx, project, "--cache-dir", str(legit), "pull").returncode == 0
    assert blob_data_files(legit), (
        "control: --cache-dir wrote nothing, so a refused [cache] proves nothing"
    )

    (project / "ocx.toml").write_text(
        f'[tools]\ntool = "{ocx.registry}/{pkg.short}"\n\n[cache]\ndir = "{redirected.as_posix()}"\n',
        encoding="utf-8",
    )
    result = _run_in(ocx, project, "pull")

    assert result.returncode == 78, result.stderr
    assert not redirected.exists(), "the project file's [cache] dir was honoured"


def test_blob_dir_flag_reaches_child_ocx(
    ocx: OcxRunner,
    second_home: OcxRunner,
    ocx_binary: Path,
    published_package: PackageInfo,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """`--blob-dir` is inherited by an `ocx` started from inside `package exec`."""
    pkg = published_package
    (tmp_path / "other-src").mkdir()
    other = make_package(
        ocx, f"{unique_repo}_other", "1.0.0", tmp_path / "other-src", bins=["other"]
    )
    other_ref = _digest_ref(other, ocx.registry)
    blob_dir = tmp_path / "dir"
    assert (
        _pull(
            second_home, "--cache-dir", str(blob_dir), "package", "pull", other_ref
        ).returncode
        == 0
    )
    assert _pull(ocx, "package", "pull", pkg.short).returncode == 0

    result = _pull(
        ocx,
        "--blob-dir",
        str(blob_dir / "blobs"),
        "package",
        "exec",
        pkg.short,
        "--",
        str(ocx_binary),
        "--offline",
        "package",
        "pull",
        other_ref,
    )

    assert result.returncode == 0, result.stderr
    stored = ocx.run("--offline", "package", "which", other_ref, check=False)
    assert stored.returncode == 0, (
        "the child reported success but never stored the package"
    )


def test_blob_dir_alone_never_resolves_a_tag(
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A blob directory holds content by digest only; an offline home cannot turn a tag into one with it."""
    pkg = published_package
    export = tmp_path / "export"
    exported = ocx.run("package", "export", pkg.short, "-o", str(export), check=False)
    assert exported.returncode == 0, exported.stderr

    result = _pull(
        second_home,
        "--offline",
        "--blob-dir",
        str(export / "blobs"),
        "package",
        "install",
        pkg.short,
    )

    assert result.returncode == 81, result.stderr
    detail: Any = json.loads(result.stdout)["error"]["detail"]
    assert detail == "index_resolution_blocked"


def test_guard_counts_a_cold_lock_pinned_pull(
    ocx: OcxRunner,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """Red control: with no warm cache the same pull needs the registry, so the guard counts and the pull fails."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    project = _project(ocx, tmp_path, pkg)

    registry_guard.deny(second_home)
    registry_guard.reset()
    result = _run_in(second_home, project, "pull")

    assert result.returncode != 0, "a cold pull behind a denied registry succeeded"
    assert registry_guard.count > 0, (
        "the guard saw no request, so a zero elsewhere proves nothing"
    )


def test_guard_counts_an_install_an_import_cannot_serve(
    ocx: OcxRunner,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """Red control: after an import, a package the export never held needs the registry and the guard counts it."""
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    held = make_package(ocx, f"{unique_repo}_a", "1.0.0", tmp_path / "a")
    absent = make_package(ocx, f"{unique_repo}_b", "1.0.0", tmp_path / "b")
    out = tmp_path / "export"
    ocx.json("package", "export", "-o", str(out), held.fq)

    registry_guard.deny(second_home)
    registry_guard.reset()
    imported = second_home.run("package", "import", str(out), check=False)
    assert imported.returncode == 0, imported.stderr
    assert registry_guard.count == 0, registry_guard.requests

    result = second_home.run("package", "install", absent.short, check=False)

    assert result.returncode != 0
    assert registry_guard.count > 0, (
        "the guard saw no request, so a zero elsewhere proves nothing"
    )


def test_a_relative_ocx_cache_dir_resolves_against_the_working_directory(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """A relative `OCX_CACHE_DIR` names a directory under the working directory of the pull."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    project = _project(ocx, tmp_path, pkg)

    pulled = subprocess.run(
        [str(ocx.binary), "pull"],
        cwd=project,
        capture_output=True,
        text=True,
        env={**ocx.env, "OCX_CACHE_DIR": "relcache"},
        check=False,
    )

    assert pulled.returncode == 0, pulled.stderr
    cache = project / "relcache"
    assert len(blob_data_files(cache)) >= 3, f"{cache} holds no blob at all"
    _assert_every_blob_verifies(cache)


def test_cache_layout_and_mark(
    ocx: OcxRunner,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A pull writes `ocx-cache.json` and `blobs/`; `blobs/` then serves as a blob directory."""
    ref = _digest_ref(published_package, ocx.registry)
    cache = tmp_path / "cache"

    # `ocx` published the package and already holds it; a fresh home reaches the registry.
    pulled = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert pulled.returncode == 0, pulled.stderr
    assert sorted(p.name for p in cache.iterdir()) == ["blobs", "ocx-cache.json"]
    mark = cache / "ocx-cache.json"
    assert json.loads(mark.read_text(encoding="utf-8")) == {"schema_version": 1}
    assert (cache / "blobs" / "ocx-export.json").is_file()
    assert blob_data_files(cache), "no blob below blobs/"

    # An existing mark is never rewritten: an empty one means "never pruned".
    mark.write_text("", encoding="utf-8")
    second = make_package(
        ocx, f"{published_package.repo}_second", "1.0.0", tmp_path, bins=["second"]
    )
    again = _pull(
        second_home,
        "--cache-dir",
        str(cache),
        "package",
        "pull",
        _digest_ref(second, ocx.registry),
    )
    assert again.returncode == 0, again.stderr
    assert mark.read_text(encoding="utf-8") == ""


def test_blobs_of_a_cache_serve_an_unreachable_registry(
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """`--blob-dir <cache>/blobs` reads the cache while the registry refuses every request."""
    ref = _digest_ref(published_package, ocx.registry)
    cache = tmp_path / "cache"
    warm = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)
    assert warm.returncode == 0, warm.stderr

    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)
    registry_guard.deny(third_home)
    registry_guard.reset()
    result = _pull(
        third_home, "--blob-dir", str(cache / "blobs"), "package", "pull", ref
    )

    assert result.returncode == 0, result.stderr
    assert registry_guard.count == 0, registry_guard.requests


@pytest.mark.parametrize("overlap", ["home", "inside_home", "around_home", "blob_dir"])
def test_no_mark_where_the_cache_overlaps_the_home_or_a_blob_dir(
    overlap: str,
    ocx: OcxRunner,
    ocx_binary: Path,
    registry: str,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A directory equal to, inside or around the home or a blob directory is never marked."""
    ref = _digest_ref(published_package, registry)
    outer = tmp_path / "outer"
    home = outer / "home"
    home.mkdir(parents=True)
    runner = OcxRunner(ocx_binary, home, registry)
    args: list[str] = []
    if overlap == "home":
        cache = home
    elif overlap == "inside_home":
        cache = home / "nested-cache"
    elif overlap == "around_home":
        cache = outer
    else:
        cache = tmp_path / "shared"
        (cache / "sub").mkdir(parents=True)
        args = ["--blob-dir", str(cache / "sub")]

    result = _pull(runner, *args, "--cache-dir", str(cache), "package", "pull", ref)

    assert result.returncode == 0, result.stderr
    # Only the cache writes this file; the home has a `blobs/` of its own.
    assert (cache / "blobs" / "ocx-export.json").is_file(), (
        "no blob was written to the cache"
    )
    assert not (cache / "ocx-cache.json").exists()


@pytest.mark.parametrize("kind", ["dir_is_a_file", "blobs_is_a_link"])
def test_an_unusable_cache_directory_is_one_warning(
    kind: str,
    second_home: OcxRunner,
    published_package: PackageInfo,
    ocx: OcxRunner,
    tmp_path: Path,
) -> None:
    """`dir` as a file, or a link below it: one warning, and the pull succeeds."""
    ref = _digest_ref(published_package, ocx.registry)
    cache = tmp_path / "cache"
    outside = tmp_path / "outside"
    if kind == "dir_is_a_file":
        cache.write_text("not a directory", encoding="utf-8")
    else:
        cache.mkdir()
        outside.mkdir()
        (cache / "blobs").symlink_to(outside, target_is_directory=True)

    result = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert result.returncode == 0, result.stderr
    warnings = [line for line in result.stderr.splitlines() if "blob cache" in line]
    assert len(warnings) == 1, result.stderr
    assert _package_root(result, ref).is_dir()
    assert not outside.exists() or list(outside.iterdir()) == []


def _warm(
    runner: OcxRunner, second: OcxRunner, pkg: PackageInfo, cache: Path
) -> tuple[str, Path]:
    """Fill `cache` from the home `second`; returns the reference and its largest blob."""
    ref = _digest_ref(pkg, runner.registry)
    warm = _pull(second, "--cache-dir", str(cache), "package", "pull", ref)
    assert warm.returncode == 0, warm.stderr
    return ref, max(blob_data_files(cache), key=lambda p: p.stat().st_size)


def _skip_as_root(locked: Path) -> None:
    if os.access(locked, os.R_OK if locked.is_file() else os.W_OK):
        pytest.skip("running as root: permission bits do not stop it")


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes and links")
@pytest.mark.parametrize(
    "problem", ["unreadable", "link", "directory", "file_in_place_of_directory"]
)
def test_a_broken_cache_entry_is_one_warning_and_a_miss(
    problem: str,
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """Each kind of bad entry names its blob in one warning, and the pull gets it from the registry."""
    cache = tmp_path / "cache"
    ref, layer = _warm(ocx, second_home, published_package, cache)
    digest = _recorded_digest(layer)
    if problem == "unreadable":
        layer.chmod(0)
        _skip_as_root(layer)
    elif problem == "link":
        copy = tmp_path / "copy"
        copy.write_bytes(layer.read_bytes())
        layer.unlink()
        layer.symlink_to(copy)
    elif problem == "directory":
        layer.unlink()
        layer.mkdir()
    else:
        shutil.rmtree(layer.parent)
        layer.parent.write_text("", encoding="utf-8")
    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)

    result = _pull(third_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert result.returncode == 0, result.stderr
    warnings = [
        line
        for line in result.stderr.splitlines()
        if line.startswith("warning:") and digest in line
    ]
    assert len(warnings) == 1, result.stderr
    assert _package_root(result, ref).is_dir()


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes and links")
@pytest.mark.parametrize("kind", ["read_only", "registry_is_a_link"])
def test_a_cache_that_cannot_be_written_warns_once(
    kind: str,
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A read-only directory, or a link at `blobs/<registry>`: one warning for all blobs of the pull."""
    ref = _digest_ref(published_package, ocx.registry)
    cache = tmp_path / "cache"
    outside = tmp_path / "outside"
    outside.mkdir()
    cache.mkdir()
    if kind == "read_only":
        cache.chmod(0o555)
        _skip_as_root(cache)
    else:
        (cache / "blobs").mkdir()
        slug = re.sub(r"[^a-zA-Z0-9._-]", "_", ocx.registry)
        (cache / "blobs" / slug).symlink_to(outside, target_is_directory=True)

    try:
        result = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)
    finally:
        cache.chmod(0o755)

    assert result.returncode == 0, result.stderr
    warnings = [
        line
        for line in result.stderr.splitlines()
        if line.startswith("warning:") and "cache" in line
    ]
    assert len(warnings) == 1, result.stderr
    effect = {
        "read_only": "new blobs are not kept",
        "registry_is_a_link": "neither read nor kept",
    }[kind]
    assert effect in warnings[0], result.stderr
    if kind == "read_only":
        assert "ermission denied" in warnings[0], "no reason given"
    assert _package_root(result, ref).is_dir()
    assert list(outside.iterdir()) == []


def _snapshot(root: Path) -> dict[Path, tuple[bytes | None, int]]:
    """Every path below `root`, `root` included, with its bytes and modification time."""
    return {
        p: (p.read_bytes() if p.is_file() else None, p.stat().st_mtime_ns)
        for p in [root, *root.rglob("*")]
    }


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes")
def test_a_hit_in_a_cache_that_cannot_be_written_is_silent(
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """Every blob is in the cache: a pull that may not write it prints no warning."""
    cache = tmp_path / "cache"
    ref, _ = _warm(ocx, second_home, published_package, cache)
    directories = [cache, *(p for p in cache.rglob("*") if p.is_dir())]
    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)

    try:
        for directory in directories:
            directory.chmod(0o555)
        _skip_as_root(cache)
        result = _pull(third_home, "--cache-dir", str(cache), "package", "pull", ref)
    finally:
        for directory in directories:
            directory.chmod(0o755)

    assert result.returncode == 0, result.stderr
    assert "warning:" not in result.stderr, result.stderr


def test_a_read_only_cache_is_used_and_never_changed(
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """`read_only = true`: a damaged entry warns and stays, a miss is silent, no byte and no time changes."""
    cache = tmp_path / "cache"
    ref, layer = _warm(ocx, second_home, published_package, cache)
    damaged = _recorded_digest(layer)
    flip_byte(layer)
    missing = next(p for p in blob_data_files(cache) if p != layer)
    missing.unlink()
    # Old enough that a use would be recorded.
    for data in blob_data_files(cache):
        os.utime(data, (0, 0))
    before = _snapshot(cache)
    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)
    (third_home.ocx_home / "config.toml").write_text(
        "[cache]\nread_only = true\n", encoding="utf-8"
    )

    result = _pull(third_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert result.returncode == 0, result.stderr
    warnings = [
        line for line in result.stderr.splitlines() if line.startswith("warning:")
    ]
    assert len(warnings) == 1 and damaged in warnings[0], result.stderr
    assert "discard" not in warnings[0], result.stderr
    assert _package_root(result, ref).is_dir()
    assert _snapshot(cache) == before


def test_a_read_only_cache_without_blobs_is_one_warning(
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A missing mount or a wrong path: one warning names `<dir>/blobs`, and nothing is created."""
    ref = _digest_ref(published_package, ocx.registry)
    cache = tmp_path / "not-mounted"
    (second_home.ocx_home / "config.toml").write_text(
        "[cache]\nread_only = true\n", encoding="utf-8"
    )

    result = _pull(second_home, "--cache-dir", str(cache), "package", "pull", ref)

    assert result.returncode == 0, result.stderr
    warnings = [
        line for line in result.stderr.splitlines() if line.startswith("warning:")
    ]
    assert len(warnings) == 1 and str(cache / "blobs") in warnings[0], result.stderr
    assert not cache.exists()


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX links")
def test_a_link_at_the_cache_directory_is_followed(
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """`dir` itself may be a link to a directory."""
    real = tmp_path / "real"
    real.mkdir()
    link = tmp_path / "link"
    link.symlink_to(real, target_is_directory=True)

    _warm(ocx, second_home, published_package, link)

    assert blob_data_files(real / "blobs")


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes")
def test_a_job_that_damaged_the_cache_does_not_fail_the_next(
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    published_package: PackageInfo,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """One blob overwritten, one unreadable, a planted "complete" mark: the next job pulls and copies."""
    cache = tmp_path / "cache"
    leaf, signatures = _sign_twice(ocx.registry, published_package)
    ref, layer = _warm(ocx, second_home, published_package, cache)
    others = [p for p in blob_data_files(cache) if p != layer]
    flip_byte(layer)
    others[0].chmod(0)
    for data in others:
        referrer_storage.plant_list(data.parent, [])
    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)

    pulled = _pull(third_home, "--cache-dir", str(cache), "package", "pull", ref)
    assert pulled.returncode == 0, pulled.stderr
    assert _package_root(pulled, ref).is_dir()

    copied = _pull(
        third_home,
        "--cache-dir",
        str(cache),
        "package",
        "copy",
        f"{ocx.registry}/{published_package.short}",
        "-i",
        f"{ocx.registry}/{unique_repo}_copy:1.0.0",
    )
    assert copied.returncode == 0, copied.stderr
    assert _referrers(ocx.registry, f"{unique_repo}_copy", leaf) == signatures


def _sign_twice(registry: str, pkg: PackageInfo) -> tuple[str, set[str]]:
    """Attach two referrers to the leaf of `pkg`; returns the leaf and the referrer digests."""
    leaf = fetch_platform_manifest_digest(registry, pkg.repo, pkg.tag)
    body, _ = fetch_manifest_raw(registry, pkg.repo, leaf)
    signatures = {
        push_referrer(
            registry,
            pkg.repo,
            leaf,
            len(body),
            artifact_type="application/vnd.ocx.test.cache+json",
            payload=payload,
        )[0]
        for payload in (b"first", b"second")
    }
    return leaf, signatures


def _referrers(registry: str, repo: str, subject: str) -> set[str]:
    status, index = list_referrers(registry, repo, subject)
    assert status == 200 and index is not None, status
    return {entry["digest"] for entry in index["manifests"]}


def _plant_listing(root: Path, leaf: str, *names: str) -> None:
    """Write a "complete" referrer listing of `names` beside the blob `leaf` under `root`."""
    # By content: the home keeps no `digest` file.
    (entry,) = [
        p.parent
        for p in blob_data_files(root)
        if "sha256:" + hashlib.sha256(p.read_bytes()).hexdigest() == leaf
    ]
    referrer_storage.plant_list(entry, list(names))


def _copy(
    runner: OcxRunner, pkg: PackageInfo, target: str, *flags: str
) -> subprocess.CompletedProcess[str]:
    return _pull(
        runner,
        *flags,
        "package",
        "copy",
        f"{runner.registry}/{pkg.short}",
        "-i",
        f"{runner.registry}/{target}:1.0.0",
    )


@pytest.mark.parametrize("flag", ["--cache-dir", "--blob-dir"])
def test_a_complete_mark_never_stops_copy_asking_the_registry(
    flag: str,
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """A mark with one signature missing: from the cache or a blob directory, both are copied."""
    leaf, signatures = _sign_twice(ocx.registry, published_package)
    listed = min(signatures)
    store = tmp_path / "store"
    _warm(ocx, second_home, published_package, store)
    _plant_listing(store, leaf, listed)
    target = f"{unique_repo}_copy"

    # A blob directory is the `blobs/` level of a cache.
    root = store if flag == "--cache-dir" else store / "blobs"

    copied = _copy(second_home, published_package, target, flag, str(root))

    assert copied.returncode == 0, copied.stderr
    assert _referrers(ocx.registry, target, leaf) == signatures


@pytest.mark.parametrize("marked", ["cache", "home", "blob-dir"])
def test_offline_export_needs_a_complete_listing_outside_the_cache(
    marked: str,
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A mark in the cache or the home fails and names `--no-referrers`; in a blob directory it counts."""
    cache = tmp_path / "cache"
    ref, _ = _warm(ocx, second_home, published_package, cache)
    leaf = ref.partition("@")[2]
    flags: list[str] = []
    if marked == "blob-dir":
        root = tmp_path / "attached"
        shutil.copytree(cache / "blobs", root)
        flags = ["--blob-dir", str(root)]
    else:
        root = cache if marked == "cache" else Path(second_home.env["OCX_HOME"]) / "blobs"
    _plant_listing(root, leaf)

    result = _pull(
        second_home,
        "--offline",
        "--cache-dir",
        str(cache),
        *flags,
        "package",
        "export",
        "-p",
        published_package.platform,
        "-o",
        str(tmp_path / "export"),
        f"{ocx.registry}/{ref}",
    )

    if marked == "blob-dir":
        assert result.returncode == 0, result.stderr
    else:
        assert result.returncode == 81, result.stderr
        assert "--no-referrers" in result.stderr


def test_a_cache_list_alone_never_stands_in_for_an_unreachable_registry(
    ocx: OcxRunner,
    second_home: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """Export with the registry down fails rather than exporting the signatures the cache chose to list."""
    leaf, signatures = _sign_twice(ocx.registry, published_package)
    cache = tmp_path / "cache"
    ref, _ = _warm(ocx, second_home, published_package, cache)
    listed = min(signatures)
    _plant_listing(cache, leaf, listed)
    # The listed referrer's blobs are in the cache too, so only the missing listing can fail the export.
    fetched = _pull(
        second_home,
        "--cache-dir",
        str(cache),
        "package",
        "export",
        "-p",
        published_package.platform,
        "-o",
        str(tmp_path / "online"),
        f"{ocx.registry}/{ref}",
    )
    assert fetched.returncode == 0, fetched.stderr
    shutil.copytree(tmp_path / "online" / "blobs", cache / "blobs", dirs_exist_ok=True)
    # The export wrote its own, full listings; only the planted ones may be left.
    for listing in referrer_storage.list_files(cache / "blobs"):
        listing.unlink()
    _plant_listing(cache, leaf, listed)
    # A list that names itself ends the walk without another question to the registry.
    _plant_listing(cache, listed, listed)

    registry_guard.deny(second_home)
    result = _pull(
        second_home,
        "--cache-dir",
        str(cache),
        "package",
        "export",
        "-p",
        published_package.platform,
        "-o",
        str(tmp_path / "export"),
        f"{ocx.registry}/{ref}",
    )

    assert result.returncode != 0, result.stdout


@pytest.mark.parametrize("planted", ["nothing_serves_it", "names_no_subject"])
def test_export_ignores_a_planted_name_in_the_cache(
    planted: str,
    ocx: OcxRunner,
    second_home: OcxRunner,
    published_package: PackageInfo,
    tmp_path: Path,
) -> None:
    """A cache writer adds a name to the list: the export succeeds and does not list it."""
    cache = tmp_path / "cache"
    ref, layer = _warm(ocx, second_home, published_package, cache)
    leaf = ref.partition("@")[2]
    name = (
        "sha256:" + "0" * 64
        if planted == "nothing_serves_it"
        else _recorded_digest(layer)
    )
    _plant_listing(cache, leaf, name)
    out = tmp_path / "export"

    result = _pull(
        second_home,
        "--cache-dir",
        str(cache),
        "package",
        "export",
        "-p",
        published_package.platform,
        "-o",
        str(out),
        f"{ocx.registry}/{ref}",
    )

    assert result.returncode == 0, result.stderr
    assert referrer_storage.list_files(out / "blobs"), "control: the export wrote its lists"
    assert name not in referrer_storage.named(out / "blobs")


def test_referrers_planted_in_the_cache_are_neither_copied_nor_exported(
    ocx: OcxRunner,
    ocx_binary: Path,
    second_home: OcxRunner,
    published_package: PackageInfo,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """A cache writer lists a servable self-anchored referrer, a missing blob and a non-manifest blob."""
    leaf, signatures = _sign_twice(ocx.registry, published_package)
    cache = tmp_path / "cache"
    ref, layer = _warm(ocx, second_home, published_package, cache)
    body, _ = fetch_manifest_raw(ocx.registry, published_package.repo, leaf)
    config = b"{}"
    config_digest = "sha256:" + hashlib.sha256(config).hexdigest()
    forged = json.dumps(
        {
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "artifactType": "application/vnd.ocx.test.planted+json",
            "config": {
                "mediaType": "application/vnd.oci.empty.v1+json",
                "digest": config_digest,
                "size": len(config),
            },
            "layers": [],
            "subject": {
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "digest": leaf,
                "size": len(body),
            },
        }
    ).encode()
    registry_dir = layer.parents[3]
    planted: dict[str, bytes] = {}
    for data in (forged, config):
        hex_digest = hashlib.sha256(data).hexdigest()
        entry = registry_dir / "sha256" / hex_digest[:2] / hex_digest[2:32]
        entry.mkdir(parents=True, exist_ok=True)
        (entry / "data").write_bytes(data)
        (entry / "digest").write_text(f"sha256:{hex_digest}", encoding="utf-8")
        planted[f"sha256:{hex_digest}"] = data
    forged_digest = "sha256:" + hashlib.sha256(forged).hexdigest()
    names = [forged_digest, "sha256:" + "0" * 64, _recorded_digest(layer)]
    _plant_listing(cache, leaf, *names)

    (third_home,) = _homes(ocx_binary, ocx.registry, tmp_path, 1)
    target = f"{unique_repo}_copy"
    copied = _copy(third_home, published_package, target, "--cache-dir", str(cache))
    assert copied.returncode == 0, copied.stderr
    assert _referrers(ocx.registry, target, leaf) == signatures

    out = tmp_path / "export"
    exported = _pull(
        third_home,
        "--cache-dir",
        str(cache),
        "package",
        "export",
        "-p",
        published_package.platform,
        "-o",
        str(out),
        f"{ocx.registry}/{ref}",
    )
    assert exported.returncode == 0, exported.stderr
    held = {_recorded_digest(data) for data in blob_data_files(out)}
    marked = referrer_storage.named(out / "blobs")
    assert signatures <= marked, "control: the real referrers were not exported"
    # The layer is real content of the package; only its list entry would be planted.
    assert not marked & set(names), marked
    assert forged_digest not in held
