# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for CI runner setups: a new OCX home per job, one cache.

Each job sets `OCX_HOME="$JOB_TEMP/ocx"` and `OCX_CACHE_DIR`, then pulls a
locked project and empties its home.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from src import forward_proxy as forward_proxy_mod
from src import registry_guard as registry_guard_mod
from src.export_dir import blob_data_files
from src.helpers import make_package
from src.registry import fetch_manifest_raw, fetch_platform_manifest_digest
from src.runner import OcxRunner, PackageInfo
from tests.test_blob_cache import _project, _recorded_digest, _run_in
from tests.test_read_only_removal import REMOVE_HOME

pytestmark = pytest.mark.command("pull")

_ROOT = sys.platform != "win32" and os.geteuid() == 0
posix_only = pytest.mark.skipif(sys.platform == "win32", reason="POSIX modes and shell")


def _job(ocx: OcxRunner, job_temp: Path, cache: Path) -> OcxRunner:
    """The runner of one CI job: a home that does not exist yet and the machine's cache."""
    job = OcxRunner(ocx.binary, job_temp / "ocx", ocx.registry)
    job.env["OCX_CACHE_DIR"] = str(cache)
    return job


def _layer_digests(pkg: PackageInfo, registry: str) -> set[str]:
    leaf = fetch_platform_manifest_digest(registry, pkg.repo, pkg.tag)
    manifest, _ = fetch_manifest_raw(registry, pkg.repo, leaf)
    return {layer["digest"] for layer in json.loads(manifest)["layers"]}


@posix_only
@pytest.mark.parametrize(
    "read_only",
    [
        False,
        pytest.param(
            True,
            marks=pytest.mark.skipif(
                _ROOT, reason="root removes read-only directories"
            ),
        ),
    ],
)
def test_second_job_with_a_new_home_downloads_nothing(
    read_only: bool,
    ocx: OcxRunner,
    forward_proxy: forward_proxy_mod.ForwardProxy,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """Job 2 asks for no blob; `read_only = false` allows plain `rm -rf`, the default needs the documented command."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    project = _project(ocx, tmp_path, pkg)
    cache = tmp_path / "cache"
    machine_config = tmp_path / "machine.toml"
    machine_config.write_text(f"[packages]\nread_only = {str(read_only).lower()}\n")
    layers = _layer_digests(pkg, ocx.registry)

    blob_requests = []
    for name in ("job1", "job2"):
        job = _job(ocx, tmp_path / name, cache)
        job.env |= {
            "OCX_CONFIG": str(machine_config),
            "HTTP_PROXY": forward_proxy.url,
            "http_proxy": forward_proxy.url,
            "NO_PROXY": "",
            "no_proxy": "",
        }
        forward_proxy.requests.clear()

        pulled = _run_in(job, project, "pull")

        assert pulled.returncode == 0, pulled.stderr
        manifests, blobs = forward_proxy.registry_calls()
        blob_requests.append(blobs)
        if name == "job2":
            assert forward_proxy.requests == [], (manifests, blobs)

        home = job.ocx_home
        assert home.is_dir()
        plain = subprocess.run(
            ["rm", "-rf", str(home)], capture_output=True, check=False
        )
        if read_only:
            assert plain.returncode != 0 and home.exists(), (
                "protection did not stop a plain rm -rf"
            )
            subprocess.run(["sh", "-ec", REMOVE_HOME], env=job.env, check=True)
        else:
            assert plain.returncode == 0, plain.stderr
        assert not home.exists()

    first, second = blob_requests
    for digest in layers:
        assert any(digest in line for line in first), (
            f"job 1 did not download layer {digest}: {first}"
        )
    assert second == []


def test_offline_pull_on_a_clean_home_needs_only_the_warm_cache(
    ocx: OcxRunner,
    registry_guard: registry_guard_mod.RegistryGuard,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """`ocx --offline pull` of a locked project works from the cache; each missing blob of it fails the pull."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    project = _project(ocx, tmp_path, pkg)
    cache = tmp_path / "cache"
    warm = _run_in(_job(ocx, tmp_path / "warm", cache), project, "pull")
    assert warm.returncode == 0, warm.stderr

    def offline_pull(name: str) -> subprocess.CompletedProcess[str]:
        job = registry_guard.deny(_job(ocx, tmp_path / name, cache))
        return _run_in(job, project, "--offline", "pull")

    cold = offline_pull("offline")

    assert cold.returncode == 0, cold.stderr
    assert registry_guard.count == 0, registry_guard.requests

    blobs = blob_data_files(cache)
    needed = {_recorded_digest(data) for data in blobs}
    leaf = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    config = json.loads(fetch_manifest_raw(ocx.registry, pkg.repo, leaf)[0])["config"][
        "digest"
    ]
    assert needed == {leaf, config} | _layer_digests(pkg, ocx.registry)
    for index, data in enumerate(blobs):
        hidden = data.rename(data.with_name("hidden"))
        missing = offline_pull(f"missing{index}")
        hidden.rename(data)
        assert missing.returncode != 0, f"pull passed without {_recorded_digest(data)}"
