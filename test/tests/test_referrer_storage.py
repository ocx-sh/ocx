# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The referrer list beside a subject: lifetime in the home, the cache and exports, cosign tags and locking.

Design record: ``.claude/artifacts/adr_referrer_storage.md``. Key signers only, so no Sigstore stack is needed.
"""
from __future__ import annotations

import itertools
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import pytest

from src import referrer_storage as store
from src import registry_guard as registry_guard_mod
from src.export_dir import run_together
from src.helpers import make_package
from src.registry import (
    delete_manifest,
    fetch_manifest_digest,
    fetch_manifest_raw,
    fetch_platform_manifest_digest,
    get_manifest,
    push_blob,
    push_manifest,
)
from src.runner import OcxRunner, current_platform
from tests import test_patch_v2_gc_freeze as gc
from tests import test_publisher_trust as trust
from tests.test_publisher_trust import (
    KEY_PASSWORD,
    Declared,
    Key,
    assert_refused,
    publish,
    write_root,
)
from tests.test_publisher_trust_offline import (
    _export,
    _import,
    _install,
    _ok,
    _second_home,
)
from tests.test_publisher_trust_pinned import _go, _home, _remove
from tests.test_referrer_storage_mixed import (
    PREDICATE,
    bundle,
    list_signers,
    offline,
    sign_tag,
)
from tests.test_sbom import SBOM_CYCLONEDX_MEDIA_TYPE, push_sbom_referrer

index_server, key_a, key_b = trust.index_server, trust.key_a, trust.key_b
rig = gc.rig
#: The rule-set helpers want their own key type.
patch_key = gc.key_a

pytestmark = pytest.mark.command(
    "clean", "install", "package_verify", "package_sbom", "package_export", "package_import",
    "package_copy", "package_vendor", "cache_prune",
)

posix_permissions = pytest.mark.skipif(
    sys.platform == "win32" or os.geteuid() == 0,
    reason="needs file permissions that bind: not Windows, not root",
)

DAY = 86_400

# ──────────────────────────────────────────────────────────────────────────────
# Helpers
# ──────────────────────────────────────────────────────────────────────────────


def _signed(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, server, key: Key,
) -> tuple[Declared, str, str]:
    """A package listing `key` with one bundle; returns it, the referrer and its signature blob."""
    d = publish(ocx, unique_repo, tmp_path, server, [key.entry])
    referrer, blob = bundle(ocx, key, d)
    return d, referrer, blob


def _plain(ocx: OcxRunner, repo: str, tmp_path: Path) -> tuple[str, str]:
    """A package with no signer list, named physically; returns the reference and the platform digest."""
    pkg = make_package(ocx, repo, "1.0.0", tmp_path)
    return f"{ocx.registry}/{pkg.short}", fetch_platform_manifest_digest(ocx.registry, repo, "1.0.0")


def _package(
    runner: OcxRunner, command: str, *args: str, flags: tuple[str, ...] = (),
) -> subprocess.CompletedProcess[str]:
    return _go(runner, *flags, "package", command, "-p", current_platform(), *args)


def _attached(export: Path, *, index: bool = True) -> tuple[str, ...]:
    flags = ("--offline", "--blob-dir", str(export / "blobs"))
    return (*flags, "--index", str(export / "index")) if index else flags


def _indexed_home(home: OcxRunner, tmp_path: Path, server, d: Declared, name: str) -> OcxRunner:
    """An empty home that holds only the index of `d`."""
    fresh = _second_home(home, tmp_path, server, name)
    _ok(_go(fresh, "index", "update", f"ocx.sh/{d.repository}"))
    return fresh


def _referrer_data(registry: str, repo: str, referrer: str) -> list[str]:
    """The referrer's own digest and the digests of its config and layers."""
    manifest = get_manifest(registry, repo, referrer)
    return [referrer, manifest["config"]["digest"], *(layer["digest"] for layer in manifest["layers"])]


def _age(path: Path, days: int = 40) -> None:
    used = time.time() - days * DAY
    os.utime(path, (used, used))


# ──────────────────────────────────────────────────────────────────────────────
# Lifetime in the home
# ──────────────────────────────────────────────────────────────────────────────


def test_verify_passes_offline_after_clean_and_uninstall_collects_the_signature(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d, referrer, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    content = _referrer_data(ocx.registry, d.pkg.repo, referrer)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    blobs = home.ocx_home / "blobs"
    assert store.listed(blobs, d.leaf_digest) == {referrer}
    assert all(store.has_data(blobs, digest) for digest in content)
    registry_guard.deny(home)

    _ok(_go(home, "clean"))
    _ok(offline(home, d, "verify"))

    _ok(_go(home, "package", "uninstall", d.logical))
    _ok(_go(home, "clean"))
    assert not store.list_files(blobs), store.list_files(blobs)
    assert not [digest for digest in content if store.has_data(blobs, digest)]


def test_a_shared_sbom_document_outlives_one_of_its_two_packages(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    packages = []
    consumer = _home(ocx, tmp_path, index_server)
    for name in ("one", "two"):
        (tmp_path / name).mkdir()
        ref, leaf = _plain(ocx, f"{unique_repo}_{name}", tmp_path / name)
        repo = f"{unique_repo}_{name}"
        body, _ = fetch_manifest_raw(ocx.registry, repo, leaf)
        push_sbom_referrer(ocx.registry, repo, leaf, len(body), media_type=SBOM_CYCLONEDX_MEDIA_TYPE, payload=PREDICATE)
        _ok(_export(ocx, tmp_path / name / "export", ref))
        _ok(_import(consumer, tmp_path / name / "export"))
        _ok(_package(consumer, "install", ref, flags=("--offline",)))
        packages.append((ref, leaf))
    blobs = consumer.ocx_home / "blobs"
    document = store.digest_of(PREDICATE)
    (first, first_leaf), (other, other_leaf) = packages
    assert store.listed(blobs, first_leaf) and store.listed(blobs, other_leaf)
    assert len(store.entry_dirs(blobs, document)) == 1, "stored once"
    registry_guard.deny(consumer)

    _ok(_go(consumer, "package", "uninstall", first))
    _ok(_go(consumer, "clean"))

    assert not store.listed(blobs, first_leaf), "positive control: clean collected the first"
    assert store.has_data(blobs, document)
    _ok(_package(consumer, "sbom", "--no-verify", other, flags=("--offline",)))


def test_clean_keeps_the_signature_of_an_imported_rule_set(
    rig: gc.Rig, registry_guard: registry_guard_mod.RegistryGuard, patch_key, tmp_path: Path,
) -> None:
    carried = gc.carried(rig, patch_key, tmp_path)
    manifest = gc.manifest_digest(rig.ocx.registry, carried.rules_repo, "1.0.0")
    referrers = store.registry_referrers(rig.ocx.registry, carried.rules_repo, manifest)
    assert referrers, "setup: the rule set is signed"
    home = gc.receiving_home(rig.ocx, tmp_path, "receiving", carried.rules_repo, patch_key, carried.clone)
    registry_guard.deny(home)
    imported = gc.run_in(home, carried.clone, "import", str(carried.export_dir))
    assert imported.returncode == 0, imported.stderr
    blobs = home.ocx_home / "blobs"
    assert store.listed(blobs, manifest) == set(referrers)

    gc.clean(home)

    assert store.listed(blobs, manifest) == set(referrers)
    for referrer, body in referrers.items():
        for digest in [referrer, *(layer["digest"] for layer in body["layers"])]:
            assert store.has_data(blobs, digest), digest


@posix_permissions
def test_clean_deletes_nothing_while_a_list_cannot_be_read(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d, referrer, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    blobs = home.ocx_home / "blobs"
    path = store.list_file(blobs, d.leaf_digest)
    orphan = blobs / path.relative_to(blobs).parts[0] / "sha256" / "00" / ("0" * 30)
    orphan.mkdir(parents=True)
    (orphan / "data").write_bytes(b"nobody names this")
    before = sorted(p for p in blobs.rglob("data"))
    path.chmod(0o000)
    try:
        result = _go(home, "clean")
    finally:
        path.chmod(0o644)

    _ok(result)
    assert str(path) in result.stderr, result.stderr
    assert sorted(p for p in blobs.rglob("data")) == before
    _ok(_go(home, "clean"))
    assert not (orphan / "data").exists(), "positive control: readable again, the orphan goes"
    assert store.listed(blobs, d.leaf_digest) == {referrer}


# ──────────────────────────────────────────────────────────────────────────────
# A cache that holds only a part
# ──────────────────────────────────────────────────────────────────────────────


def test_a_layer_missing_from_the_cache_is_the_only_one_downloaded(
    ocx: OcxRunner, second_home: OcxRunner, unique_repo: str, tmp_path: Path,
) -> None:
    make_package(ocx, unique_repo, "1.0.0", tmp_path, layers=3)
    leaf = fetch_platform_manifest_digest(ocx.registry, unique_repo, "1.0.0")
    layers = [x["digest"] for x in get_manifest(ocx.registry, unique_repo, leaf)["layers"]]
    assert len(layers) == 3
    ref = f"{ocx.registry}/{unique_repo}@{leaf}"
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    _ok(_go(second_home, *flags, "package", "install", ref))
    _remove(store.data_file(cache / "blobs", layers[1]).parent)
    third = tmp_path / "third"
    third.mkdir()
    runner = OcxRunner(ocx.binary, third, ocx.registry)

    with store.request_log(runner) as lines:
        result = _go(runner, *flags, "package", "install", ref)

    _ok(result)
    assert "warn" not in result.stderr.lower(), result.stderr
    assert lines, "positive control: the log sees this install"
    fetched = [d for d in layers if any(line.startswith("GET ") and f"/blobs/{d}" in line for line in lines)]
    assert fetched == [layers[1]], lines


@pytest.mark.parametrize(
    ("deleted", "code", "slug"),
    [
        ("nothing", 0, None),
        ("manifest", 81, "offline_manifest_missing"),
        ("layer", 81, "offline_mode"),
        ("signature-data", 69, "registry_unavailable"),
    ],
)
def test_an_offline_install_from_a_cache_with_one_file_deleted(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, deleted: str, code: int, slug: str | None,
) -> None:
    d, _, signature = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    layer = get_manifest(ocx.registry, d.pkg.repo, d.leaf_digest)["layers"][0]["digest"]
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, *flags))
    fresh = _indexed_home(home, tmp_path, index_server, d, "fresh")
    if deleted != "nothing":
        target = {"manifest": d.leaf_digest, "layer": layer, "signature-data": signature}[deleted]
        store.remove_data(cache / "blobs", target)
    registry_guard.deny(fresh)

    result = _install(fresh, d, "--offline", *flags)

    if slug is None:
        _ok(result)
    else:
        assert_refused(result, code, slug)


def test_a_cached_layer_the_home_already_has_ages_out(
    ocx: OcxRunner, second_home: OcxRunner, unique_repo: str, tmp_path: Path,
) -> None:
    shared = store.random_layer("shared")
    extra = store.random_layer("extra")
    platform = current_platform()
    _, (shared_digest,) = store.push_layers(ocx.registry, unique_repo, "1.0.0", [shared], platform, marker="1")
    _, (_, extra_digest) = store.push_layers(
        ocx.registry, unique_repo, "2.0.0", [shared, extra], platform, marker="2"
    )
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    _ok(_go(second_home, *flags, "package", "install", f"{ocx.registry}/{unique_repo}:1.0.0"))
    _age(store.data_file(cache / "blobs", shared_digest))

    _ok(_go(second_home, *flags, "package", "install", f"{ocx.registry}/{unique_repo}:2.0.0"))
    _ok(_go(second_home, *flags, "cache", "prune", "--max-age", "30d"))

    assert not store.has_data(cache / "blobs", shared_digest)
    assert store.has_data(cache / "blobs", extra_digest), "positive control"


def test_a_prune_by_size_removes_only_what_the_newer_version_does_not_share(
    ocx: OcxRunner, ocx_binary: Path, second_home: OcxRunner, unique_repo: str, tmp_path: Path,
) -> None:
    shared = [store.random_layer("s1", 20_000), store.random_layer("s2", 20_000)]
    platform = current_platform()
    _, old = store.push_layers(
        ocx.registry, unique_repo, "1.0.0", [*shared, store.random_layer("old", 200_000)], platform, marker="1"
    )
    _, new = store.push_layers(
        ocx.registry, unique_repo, "2.0.0", [*shared, store.random_layer("new")], platform, marker="2"
    )
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    _ok(_go(second_home, *flags, "package", "install", f"{ocx.registry}/{unique_repo}:1.0.0"))
    for path in (cache / "blobs").rglob("*"):
        if path.is_file():
            _age(path)
    third = tmp_path / "third"
    third.mkdir()
    runner = OcxRunner(ocx_binary, third, ocx.registry)
    _ok(_go(runner, *flags, "package", "install", f"{ocx.registry}/{unique_repo}:2.0.0"))
    used = [p.parent for p in (cache / "blobs").rglob("data") if p.stat().st_mtime > time.time() - DAY]
    room = sum(f.stat().st_size for entry in used for f in entry.iterdir() if f.is_file()) + 1_000

    _ok(_go(runner, *flags, "cache", "prune", "--max-size", f"{room} B"))

    assert not store.has_data(cache / "blobs", old[2]), "positive control: the older layer leaves"
    assert all(store.has_data(cache / "blobs", digest) for digest in new)


def test_a_signature_from_an_attached_export_is_not_copied_into_the_cache(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d, referrer, signature = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    publisher = _home(ocx, tmp_path, index_server)
    consumer = _indexed_home(publisher, tmp_path, index_server, d, "fresh")
    cache = tmp_path / "cache"
    registry_guard.deny(consumer)

    result = _package(
        consumer, "install", d.logical,
        flags=("--offline", "--blob-dir", str(export / "blobs"), "--cache-dir", str(cache)),
    )

    _ok(result)
    assert store.listed(consumer.ocx_home / "blobs", d.leaf_digest) == {referrer}, "positive control"
    assert not store.listed(cache / "blobs", d.leaf_digest)
    assert not store.has_data(cache / "blobs", referrer) and not store.has_data(cache / "blobs", signature)


def test_two_installs_at_once_list_the_signature_once(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d, referrer, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    home = _home(ocx, tmp_path, index_server)

    results = run_together([lambda: _install(home, d)] * 2, timeout=120)

    for result in results:
        _ok(result)
    document = store.read_list(home.ocx_home / "blobs", d.leaf_digest)
    assert [m["digest"] for m in document["manifests"]] == [referrer]


def test_an_entry_lost_from_a_shared_cache_is_written_again_by_an_online_install(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    first, _ = bundle(ocx, key_a, d)
    second, _ = bundle(ocx, key_b, d)
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, *flags))
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_b.entry])
    other = _second_home(home, tmp_path, index_server, "other")
    _ok(_install(other, d, *flags))
    assert store.listed(cache / "blobs", d.leaf_digest) == {first, second}
    store.drop_entry(cache / "blobs", d.leaf_digest, second)

    def fresh(name: str) -> OcxRunner:
        return _indexed_home(home, tmp_path, index_server, d, name)

    refused = fresh("refused")
    registry_guard.deny(refused)
    assert_refused(_install(refused, d, "--offline", *flags), 77, "publisher_mismatch")
    _ok(_install(fresh("online"), d, *flags))
    passes = fresh("passes")
    registry_guard.deny(passes)
    _ok(_install(passes, d, "--offline", *flags))


def test_a_moved_sig_tag_leaves_both_manifests_tagged_in_the_cache(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    first = sign_tag(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, *flags))
    second = sign_tag(ocx, key_b, d.pkg)
    assert second != first, "setup: the tag moved"

    _ok(_install(_second_home(home, tmp_path, index_server, "second"), d, *flags))

    assert store.tagged(cache / "blobs", d.leaf_digest, "sig") == {first, second}


# ──────────────────────────────────────────────────────────────────────────────
# A package signed only with a cosign tag
# ──────────────────────────────────────────────────────────────────────────────


def test_a_cosign_tag_signature_verifies_offline_after_an_online_install(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    tag = sign_tag(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    blobs = home.ocx_home / "blobs"
    assert store.tagged(blobs, d.leaf_digest, "sig") == {tag}
    assert store.accepted(blobs, d.leaf_digest) == {tag}
    registry_guard.deny(home)

    _ok(offline(home, d, "verify"))


def test_an_export_of_a_cosign_tag_signature_installs_and_imports_offline(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    tag = sign_tag(ocx, key_a, d.pkg)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    assert store.tagged(export / "blobs", d.leaf_digest, "sig") == {tag}
    publisher = _home(ocx, tmp_path, index_server)
    attached = _indexed_home(publisher, tmp_path, index_server, d, "attached")
    empty = _second_home(publisher, tmp_path, index_server, "empty")
    registry_guard.deny(attached)
    registry_guard.deny(empty)

    _ok(_package(attached, "install", d.logical, flags=_attached(export, index=False)))
    _ok(_go(empty, "--offline", "package", "import", "-p", current_platform(), str(export)))


def test_an_sbom_behind_the_sbom_tag_is_listed_unverified_after_an_import(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    ref, leaf = _plain(ocx, unique_repo, tmp_path)
    tag = store.push_sbom_tag(ocx.registry, unique_repo, leaf, PREDICATE)
    export = tmp_path / "export"
    _ok(_export(ocx, export, ref))
    assert store.tagged(export / "blobs", leaf, "sbom") == {tag}
    consumer = _home(ocx, tmp_path, index_server)
    registry_guard.deny(consumer)
    _ok(_import(consumer, export))

    result = _package(consumer, "sbom", "--no-verify", ref, flags=("--offline",))

    _ok(result)
    (row,) = json.loads(result.stdout)["attestations"]
    assert row["verified"] is False and row["referrer_digest"] == tag, row


def test_a_bad_bundle_and_an_old_sig_tag_from_an_unchecked_import_are_refused(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """Neither is `accepted`, so both are in one round: the refused bundle ends the check before the tag."""
    d = publish(ocx, unique_repo, tmp_path, index_server)
    referrer, _ = bundle(ocx, key_b, d)
    tag = sign_tag(ocx, key_a, d.pkg)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    home = _home(ocx, tmp_path, index_server)
    _ok(_import(home, export))
    blobs = home.ocx_home / "blobs"
    assert store.listed(blobs, d.leaf_digest) == {referrer, tag}
    assert store.accepted(blobs, d.leaf_digest) == set()
    list_signers(ocx, index_server, home, d, key_a)

    assert_refused(offline(home, d, "verify"), 77, "publisher_mismatch")
    registry_guard.deny(home)
    assert_refused(offline(home, d, "verify"), 77, "publisher_mismatch")


@pytest.mark.parametrize("signers", ["same", "changed"])
def test_an_import_adds_a_second_sig_tag_manifest_and_moves_nothing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, signers: str,
) -> None:
    """`changed` lists the new signer before the import, `same` keeps the old one."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    old = sign_tag(ocx, key_a, d.pkg)
    (signature,) = [x["digest"] for x in get_manifest(ocx.registry, d.pkg.repo, old)["layers"]]
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    delete_manifest(ocx.registry, d.pkg.repo, old)
    new = sign_tag(ocx, key_b, d.pkg)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    assert store.listed(export / "blobs", d.leaf_digest) == {new}
    if signers == "changed":
        list_signers(ocx, index_server, home, d, key_b)

    _ok(_import(home, export))
    registry_guard.deny(home)
    _ok(offline(home, d, "verify"))

    blobs = home.ocx_home / "blobs"
    assert store.tagged(blobs, d.leaf_digest, "sig") == {old, new}
    assert store.accepted(blobs, d.leaf_digest) == {old}
    assert store.has_data(blobs, signature)


def test_a_second_export_moves_the_tag_to_the_manifest_the_registry_names(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server,
) -> None:
    ref, leaf = _plain(ocx, unique_repo, tmp_path)
    tag_name = store.cosign_tag(leaf, "sig")
    body, _ = fetch_manifest_raw(ocx.registry, unique_repo, leaf)
    payload = b"payload"
    signature = {
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "artifactType": "application/vnd.dev.cosign.artifact.sig.v1+json",
        "config": {
            "mediaType": "application/vnd.oci.empty.v1+json",
            "digest": push_blob(ocx.registry, unique_repo, b"{}"), "size": 2,
        },
        "layers": [{
            "mediaType": "application/vnd.dev.cosign.simplesigning.v1+json",
            "digest": push_blob(ocx.registry, unique_repo, payload), "size": len(payload),
        }],
        "subject": {"mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": leaf, "size": len(body)},
    }
    first, _ = push_manifest(ocx.registry, unique_repo, signature, reference=tag_name)
    export = tmp_path / "export"
    _ok(_export(ocx, export, ref))
    assert store.listed(export / "blobs", leaf) == {first}, "one entry, through both doors"
    assert store.tagged(export / "blobs", leaf, "sig") == {first}
    moved = {k: v for k, v in signature.items() if k not in ("subject", "artifactType")}
    moved["annotations"] = {"org.example.moved": "1"}
    second, _ = push_manifest(ocx.registry, unique_repo, moved, reference=tag_name)
    assert fetch_manifest_digest(ocx.registry, unique_repo, tag_name) == second

    _ok(_export(ocx, export, ref))

    assert store.listed(export / "blobs", leaf) == {first, second}
    assert store.tagged(export / "blobs", leaf, "sig") == {second}


def test_a_complete_export_copies_referrers_and_tags_with_the_source_down(
    ocx: OcxRunner, second_home: OcxRunner, target_registry: str, unique_repo: str, tmp_path: Path,
    index_server, key_a: Key, registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server)
    referrer, _ = bundle(ocx, key_a, d)
    tag = sign_tag(ocx, key_a, d.pkg)
    export = tmp_path / "export"
    source = f"{ocx.registry}/{d.pkg.short}"
    _ok(_export(ocx, export, source))
    # The target is reached as 127.0.0.1 so it bypasses the refusing proxy the source goes through.
    target = target_registry.replace("localhost", "127.0.0.1")
    registry_guard.deny(second_home)
    second_home.env["NO_PROXY"] = second_home.env["no_proxy"] = "127.0.0.1"
    second_home.env["OCX_INSECURE_REGISTRIES"] = f"{ocx.registry},{target}"

    result = _go(
        second_home, "--index", str(export / "index"), "--blob-dir", str(export / "blobs"),
        "package", "copy", source, "-i", f"{target}/{d.pkg.short}",
    )

    _ok(result)
    assert "warn" not in result.stderr.lower(), result.stderr
    assert referrer in store.registry_referrers(target_registry, d.pkg.repo, d.leaf_digest)
    assert fetch_manifest_digest(target_registry, d.pkg.repo, store.cosign_tag(d.leaf_digest, "sig")) == tag


# ──────────────────────────────────────────────────────────────────────────────
# Completeness, and what an export or a copy takes
# ──────────────────────────────────────────────────────────────────────────────


def test_an_export_that_skips_a_referrer_is_not_complete_and_its_import_says_so(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    body, _ = fetch_manifest_raw(ocx.registry, d.pkg.repo, d.leaf_digest)
    push_manifest(ocx.registry, d.pkg.repo, {
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.index.v1+json",
        "artifactType": "application/vnd.example.set",
        "manifests": [],
        "subject": {"mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": d.leaf_digest, "size": len(body)},
    })
    export = tmp_path / "export"

    result = _export(ocx, export, d.logical)

    _ok(result)
    assert sum("warn" in line.lower() for line in result.stderr.splitlines()) == 1, result.stderr
    assert not store.is_complete(export / "blobs", d.leaf_digest)
    consumer = _home(ocx, tmp_path, index_server)
    registry_guard.deny(consumer)
    refused = _go(consumer, "--offline", "package", "import", "-p", current_platform(), str(export))
    assert_refused(refused, 79, "no_signatures_found")
    assert "referrers were not exported" in refused.stdout + refused.stderr


def test_a_damaged_entry_of_an_attached_directory_ends_neither_an_export_nor_a_copy(
    ocx: OcxRunner, target_registry: str, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server)
    good, _ = bundle(ocx, key_a, d)
    source = f"{ocx.registry}/{d.pkg.short}"
    attached = tmp_path / "attached"
    _ok(_export(ocx, attached, source))
    damaged = store.digest_of(b"a referrer the registry does not know")
    registry_dir = store.list_file(attached / "blobs", d.leaf_digest).parents[3]
    store.add_entry(registry_dir, d.leaf_digest, {"mediaType": store.MANIFEST_TYPE, "digest": damaged, "size": 1})
    store.add_entry(registry_dir, damaged, {"mediaType": store.MANIFEST_TYPE, "digest": damaged, "size": 1})
    (entry,) = store.entry_dirs(attached / "blobs", damaged)
    (entry / "data").write_bytes(b"other bytes")
    with_attached = ("--blob-dir", str(attached / "blobs"))
    export = tmp_path / "export"
    ocx.env["OCX_INSECURE_REGISTRIES"] += f",{target_registry}"

    exported = _export(ocx, export, source, flags=with_attached)
    copied = _go(ocx, *with_attached, "package", "copy", source, "-i", f"{target_registry}/{d.pkg.short}")

    _ok(exported)
    _ok(copied)
    assert store.listed(export / "blobs", d.leaf_digest) == {good}
    assert not store.is_complete(export / "blobs", d.leaf_digest)
    for result in (exported, copied):
        assert sum(damaged in line for line in result.stderr.splitlines()) == 1, result.stderr
    assert good in store.registry_referrers(target_registry, d.pkg.repo, d.leaf_digest)


def test_an_offline_export_from_a_home_filled_by_an_import_is_refused(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d, referrer, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    home = _home(ocx, tmp_path, index_server)
    _ok(_import(home, export))
    assert store.listed(home.ocx_home / "blobs", d.leaf_digest) == {referrer}
    assert not store.is_complete(home.ocx_home / "blobs", d.leaf_digest)
    cached = ("--cache-dir", str(tmp_path / "cache"))
    _ok(_install(_second_home(home, tmp_path, index_server, "filler"), d, *cached))

    result = _export(home, tmp_path / "again", d.logical, flags=("--offline", *cached))

    assert result.returncode == 81, result.stdout + result.stderr
    assert "--no-referrers" in result.stdout + result.stderr


def test_an_online_export_leaves_out_an_unaccepted_entry_the_registry_dropped(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d = publish(ocx, f"{unique_repo}_x", tmp_path, index_server)
    gone, _ = bundle(ocx, key_a, d)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    home = _home(ocx, tmp_path, index_server)
    _ok(_package(home, "install", "--no-verify", d.logical))
    _ok(_import(home, export))
    assert store.listed(home.ocx_home / "blobs", d.leaf_digest) == {gone}
    assert store.accepted(home.ocx_home / "blobs", d.leaf_digest) == set()
    delete_manifest(ocx.registry, d.pkg.repo, gone)
    kept, _ = bundle(ocx, key_b, d)

    _ok(_export(home, tmp_path / "again", d.logical))

    assert store.listed(tmp_path / "again" / "blobs", d.leaf_digest) == {kept}


def test_an_offline_export_carries_an_sbom_and_the_signature_on_it(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    ref, leaf, sbom, signature = _signed_sbom(ocx, unique_repo, tmp_path, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, ref))
    home = _home(ocx, tmp_path, index_server)
    registry_guard.deny(home)
    second = tmp_path / "second"

    _ok(_export(home, second, ref, flags=_attached(export)))

    for subject, expected in ((leaf, sbom), (sbom, signature)):
        assert store.listed(second / "blobs", subject) == {expected}
        assert store.is_complete(second / "blobs", subject)
        assert store.has_data(second / "blobs", expected)


def test_an_imported_sbom_manifest_verifies_offline_by_its_digest(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    ref, _, sbom, signature = _signed_sbom(ocx, unique_repo, tmp_path, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, ref))
    home = _home(ocx, tmp_path, index_server)
    _ok(_import(home, export))
    assert store.listed(home.ocx_home / "blobs", sbom) == {signature}
    registry_guard.deny(home)

    result = _go(
        home, "--offline", "package", "verify", "--key", str(key_a.public), f"{ocx.registry}/{unique_repo}@{sbom}",
    )

    _ok(result)


def _signed_sbom(ocx: OcxRunner, repo: str, tmp_path: Path, key: Key) -> tuple[str, str, str, str]:
    """A package with an SBOM referrer that is itself signed: `(ref, platform, sbom, signature)`."""
    ref, leaf = _plain(ocx, repo, tmp_path)
    body, _ = fetch_manifest_raw(ocx.registry, repo, leaf)
    sbom = push_sbom_referrer(
        ocx.registry, repo, leaf, len(body), media_type=SBOM_CYCLONEDX_MEDIA_TYPE, payload=PREDICATE,
    )
    result = ocx.run(
        "package", "sign", "--key", str(key.private), f"{repo}@{sbom}",
        check=False, env_overlay={"OCX_KEY_PASSWORD": KEY_PASSWORD},
    )
    assert result.returncode == 0, result.stderr
    (signature,) = store.registry_referrers(ocx.registry, repo, sbom)
    return ref, leaf, sbom, signature


def test_every_online_command_asks_the_registry_although_a_signature_is_stored(
    ocx: OcxRunner, target_registry: str, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d, first, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    older = tmp_path / "older"
    _ok(_export(ocx, older, d.logical))
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, *flags))
    second, _ = bundle(ocx, key_b, d)
    list_signers(ocx, index_server, home, d, key_b)
    assert store.listed(older / "blobs", d.leaf_digest) == {first}

    _ok(_package(home, "verify", d.logical, flags=flags))

    fresh = _second_home(home, tmp_path, index_server, "fresh")
    with store.request_log(fresh) as lines:
        _ok(_install(fresh, d, *flags))
    assert any(f"/referrers/{d.leaf_digest}" in line for line in lines), lines

    newer = tmp_path / "newer"
    _ok(_export(home, newer, d.logical))
    assert store.listed(newer / "blobs", d.leaf_digest) == {first, second}

    env = f"{ocx.registry},{target_registry},{index_server.host}"
    home.env["OCX_INSECURE_REGISTRIES"] = env
    source = f"{ocx.registry}/{d.pkg.short}"
    _ok(_go(
        home, "--index", str(older / "index"), "--blob-dir", str(older / "blobs"),
        "package", "copy", source, "-i", f"{target_registry}/{d.pkg.short}",
    ))
    assert {first, second} <= set(store.registry_referrers(target_registry, d.pkg.repo, d.leaf_digest))


@pytest.mark.parametrize("offline_flag", [False, True], ids=["online", "offline"])
def test_marks_planted_in_an_attached_directory_change_no_verdict(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, offline_flag: bool,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer, _ = bundle(ocx, key_b, d)
    plain = tmp_path / "plain"
    _ok(_export(ocx, plain, d.logical))
    planted = tmp_path / "planted"
    shutil.copytree(plain, planted)
    store.plant_marks(planted / "blobs", d.leaf_digest)
    assert store.accepted(planted / "blobs", d.leaf_digest) == {referrer}
    publisher = _home(ocx, tmp_path, index_server)

    verdicts = []
    for export in (plain, planted):
        home = _indexed_home(publisher, tmp_path, index_server, d, f"{export.name}-home")
        flags = ["--blob-dir", str(export / "blobs")]
        if offline_flag:
            flags.append("--offline")
            registry_guard.deny(home)
        result = _install(home, d, *flags)
        verdicts.append((result.returncode, json.loads(result.stdout).get("error", {}).get("detail")))
        assert not store.list_files(home.ocx_home / "blobs"), "a refused install keeps nothing"

    assert verdicts == [(77, "publisher_mismatch")] * 2


# ──────────────────────────────────────────────────────────────────────────────
# Bad neighbours, path length and the lock
# ──────────────────────────────────────────────────────────────────────────────


def test_twenty_imported_bad_signatures_do_not_hide_the_accepted_one(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d, good, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    bad, _ = bundle(ocx, key_b, d)
    template = get_manifest(ocx.registry, d.pkg.repo, bad)
    junk: set[str] = set()
    for number in itertools.count():
        if len(junk) == 20:
            break
        manifest = {**template, "annotations": {**template.get("annotations", {}), "junk": str(number)}}
        if store.digest_of(json.dumps(manifest).encode()) < good:
            junk.add(push_manifest(ocx.registry, d.pkg.repo, manifest)[0])
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    _ok(_import(home, export))
    assert junk <= store.listed(home.ocx_home / "blobs", d.leaf_digest), "setup: the bad ones arrived"
    registry_guard.deny(home)

    _ok(_package(home, "vendor", "-o", str(tmp_path / "tools"), d.logical, flags=("--offline",)))
    _ok(offline(home, d, "verify"))


def test_no_path_under_the_blob_store_exceeds_the_limit(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    ref, leaf, sbom, _ = _signed_sbom(ocx, unique_repo, tmp_path, key_a)
    result = ocx.run(
        "package", "sign", "--platform", current_platform(), "--signature-format", "both",
        "--key", str(key_a.private), f"{unique_repo}:1.0.0", check=False, env_overlay={"OCX_KEY_PASSWORD": KEY_PASSWORD},
    )
    assert result.returncode == 0, result.stderr
    export = tmp_path / "export"
    _ok(_export(ocx, export, ref))
    home = _home(ocx, tmp_path, index_server)
    cache = tmp_path / "cache"
    _ok(_package(home, "install", ref, flags=("--cache-dir", str(cache))))
    _ok(_import(home, export))

    for root in (home.ocx_home / "blobs", export / "blobs", cache / "blobs"):
        paths = [p.relative_to(root) for p in root.rglob("*") if len(p.relative_to(root).parts) > 1]
        assert paths, root
        # root + 1 + the registry's directory name + 56 characters.
        long = [str(p) for p in paths if len(str(p)) - len(p.parts[0]) > 56]
        assert not long, (root, long[:3])
    assert store.list_files(home.ocx_home / "blobs") and store.list_files(export / "blobs")
    assert store.listed(export / "blobs", leaf) and store.listed(export / "blobs", sbom)


@posix_permissions
def test_a_held_list_lock_warns_an_install_and_fails_an_import(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    import fcntl

    d, referrer, _ = _signed(ocx, unique_repo, tmp_path, index_server, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    blobs = home.ocx_home / "blobs"
    store.list_file(blobs, d.leaf_digest).unlink()
    _ok(_go(home, "package", "uninstall", d.logical))
    _remove(home.ocx_home / "packages")
    locks = [p.open("rb") for p in (home.ocx_home / "locks").rglob("*.lock")]
    assert locks, "setup: the first install left lock files"
    try:
        for held in locks:
            fcntl.flock(held, fcntl.LOCK_EX)
        started = time.monotonic()
        installed = _install(home, d)
        waited = time.monotonic() - started
        imported = _import(home, export)
    finally:
        for held in locks:
            held.close()

    _ok(installed)
    assert "warn" in installed.stderr.lower() and waited >= 25, (waited, installed.stderr)
    assert_refused(imported, 74, "package_manager_internal_file")
    assert not store.listed(blobs, d.leaf_digest), "nothing is recorded without the lock"
    _ok(_import(home, export))
    assert store.listed(blobs, d.leaf_digest) == {referrer}
