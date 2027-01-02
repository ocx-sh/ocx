# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for signer checks without a network.

A later offline install or pull checks the signature an online install kept,
from the home, a `--blob-dir` or the `--cache-dir`. An export carries the signer
list, and an import or an export used in place checks against it.
Key signers only, so no Sigstore stack is needed.
"""
from __future__ import annotations

import base64
import itertools
import json
import os
import shutil
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path

import pytest

from src import referrer_storage as store
from src import registry_guard as registry_guard_mod
from src.helpers import make_package
from src.registry import (
    delete_manifest,
    fetch_manifest_digest,
    fetch_manifest_raw,
    fetch_platform_manifest_digest,
    get_manifest,
    list_referrers,
    push_blob,
    push_manifest,
)
from src.runner import OcxRunner, current_platform
from tests import test_publisher_trust as trust
from tests import test_publisher_trust_pinned as pinned
from tests.test_publisher_trust import (
    Declared,
    Key,
    assert_refused,
    attest_key,
    configure,
    publish,
    sign_key,
    write_root,
)
from tests.test_publisher_trust_pinned import _go, _home, _remove

index_server, key_a, key_b = trust.index_server, trust.key_a, trust.key_b

# ──────────────────────────────────────────────────────────────────────────────
# Helpers
# ──────────────────────────────────────────────────────────────────────────────


def _ok(result: subprocess.CompletedProcess[str]) -> None:
    assert result.returncode == 0, result.stdout + result.stderr


def _install(runner: OcxRunner, d: Declared, *flags: str) -> subprocess.CompletedProcess[str]:
    return _go(runner, *flags, "package", "install", "-p", current_platform(), d.logical)


def _offline_pull(runner: OcxRunner, d: Declared, *flags: str) -> subprocess.CompletedProcess[str]:
    """Unpack `d` again from the layers the home still holds: only unpacking checks signatures."""
    _drop_packages(runner)
    return _go(runner, "--offline", *flags, "package", "pull", "-p", current_platform(), d.logical)


def _drop_packages(runner: OcxRunner) -> None:
    """Delete the unpacked packages and nothing else; the kept signatures live in the blob store."""
    packages = runner.ocx_home / "packages"
    if packages.exists():
        _remove(packages)


def _second_home(home: OcxRunner, tmp_path: Path, index_server, name: str) -> OcxRunner:
    """A runner on another empty home with the same configuration."""
    directory = tmp_path / name
    directory.mkdir()
    runner = OcxRunner(home.binary, directory, home.registry)
    configure(runner, index_server, home=directory)
    return runner


def _kept(root: Path, d: Declared) -> list[str]:
    """The referrers listed under a blob root (`<home>/blobs`, a blob directory or a cache).

    Only `d`'s platform manifest may have a list there.
    """
    expected = [store.list_file(root, d.leaf_digest)] if store.listed(root, d.leaf_digest) else []
    assert store.list_files(root) == expected, store.list_files(root)
    return sorted(store.listed(root, d.leaf_digest))


def _registry_dir(root: Path, subject: str) -> Path:
    # <root>/<slug>/<alg>/<2>/<30>/<list>
    return store.list_file(root, subject).parents[3]


def _put(registry_dir: Path, data: bytes) -> str:
    digest = store.digest_of(data)
    hex_digest = digest.split(":", 1)[1]
    path = registry_dir / "sha256" / hex_digest[:2] / hex_digest[2:32] / "data"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    (path.parent / "digest").write_text(digest, encoding="utf-8")
    return digest


def _manifest_of(root: Path, digest: str) -> dict:
    return json.loads(store.data_file(root, digest).read_bytes())


def _descriptor_of(root: Path, subject: str, digest: str) -> dict:
    (descriptor,) = [d for d in store.read_list(root, subject)["manifests"] if d["digest"] == digest]
    return descriptor


def _copy_signature(source: Path, subject: str, digest: str, root: Path) -> None:
    """Copy one kept signature (manifest, config, layers, list entry) into another blob root."""
    target = root / _registry_dir(source, subject).name
    manifest = _manifest_of(source, digest)
    for blob in [digest, manifest["config"]["digest"], *(layer["digest"] for layer in manifest["layers"])]:
        _put(target, store.data_file(source, blob).read_bytes())
    store.add_entry(target, subject, _descriptor_of(source, subject, digest))


def _blob_root(tmp_path: Path, place: str) -> Path:
    """Where `--<place> <tmp_path>/<place>` holds its blobs; a blob cache nests them under `blobs/`."""
    directory = tmp_path / place
    return directory / "blobs" if place == "cache-dir" else directory


def _copies(source: Path, subject: str, digest: str, root: Path, count: int, keep: Callable[[str], bool]) -> None:
    """List `count` distinct copies of the signature `digest` of `source`, each passing `keep`, in `root`."""
    registry_dir = root / _registry_dir(source, subject).name
    manifest = _manifest_of(source, digest)
    descriptor = _descriptor_of(source, subject, digest)
    written = 0
    for number in itertools.count():
        if written == count:
            return
        manifest["annotations"] = {**manifest.get("annotations", {}), "junk": str(number)}
        data = json.dumps(manifest).encode()
        if keep(store.digest_of(data)):
            store.add_entry(
                registry_dir, subject, {**descriptor, "digest": _put(registry_dir, data), "size": len(data)},
            )
            written += 1


def _junk(source: Path, subject: str, digest: str, root: Path, before: str, count: int = 8) -> None:
    """List `count` distinct copies of one signature in `root`, all sorting before the digest `before`.

    A round examines its first eight candidates by digest, so these leave `before` unexamined in a shared listing.
    """
    _copy_signature(source, subject, digest, root)
    _copies(source, subject, digest, root, count, lambda copy: copy < before)


def _signature_referrers(ocx: OcxRunner, d: Declared) -> list[tuple[str, dict]]:
    """Every referrer of the platform manifest, as `(digest, manifest)`."""
    status, index = list_referrers(ocx.registry, d.pkg.repo, d.leaf_digest)
    assert status == 200 and index is not None, status
    return [(r["digest"], get_manifest(ocx.registry, d.pkg.repo, r["digest"])) for r in index["manifests"]]


def _writable(root: Path) -> None:
    subprocess.run(["chmod", "-R", "u+w", str(root)], check=True)


def _signed_twice(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, first: Key, second: Key,
    listed: Key,
) -> Declared:
    d = publish(ocx, unique_repo, tmp_path, index_server, [listed.entry])
    sign_key(ocx, first, d.pkg)
    sign_key(ocx, second, d.pkg)
    return d


def _signature_of(
    home: OcxRunner, tmp_path: Path, index_server, d: Declared, signer: Key, name: str,
) -> tuple[Path, str]:
    """`signer`'s signature, kept by a home whose index lists only that signer: that blob root and its digest."""
    write_root(index_server, d.repository, d.pkg, home, d.leaf_digest, [signer.entry])
    other = _second_home(home, tmp_path, index_server, name)
    _ok(_install(other, d))
    (digest,) = _kept(other.ocx_home / "blobs", d)
    return other.ocx_home / "blobs", digest


# ──────────────────────────────────────────────────────────────────────────────
# The kept signature
# ──────────────────────────────────────────────────────────────────────────────


def test_an_offline_pull_checks_the_kept_signature(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """And a later list without the signer refuses the kept copy."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    assert len(_kept(home.ocx_home / "blobs", d)) == 1
    _ok(_go(home, "clean"))
    registry_guard.deny(home)

    _ok(_offline_pull(home, d))
    assert registry_guard.count == 0, registry_guard.requests

    registry_guard.allow(home)
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_b.entry])
    _ok(_go(home, "index", "update", f"ocx.sh/{d.repository}"))
    registry_guard.deny(home)

    assert_refused(_offline_pull(home, d), 77, "publisher_mismatch")


def test_a_dependency_keeps_its_signature(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """The root and its dependency both pass offline."""
    (tmp_path / "leaf").mkdir()
    (tmp_path / "app").mkdir()
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path / "leaf", index=False)
    configure(ocx, index_server)
    leaf_digest = fetch_platform_manifest_digest(ocx.registry, leaf.repo, leaf.tag)
    write_root(index_server, f"{unique_repo}/leaf", leaf, ocx, leaf_digest, [key_a.entry])
    app = make_package(
        ocx, f"{unique_repo}_app", "1.0.0", tmp_path / "app", index=False,
        dependencies=[{"identifier": f"ocx.sh/{unique_repo}/leaf:1.0.0@{leaf_digest}", "visibility": "public"}],
    )
    app_digest = fetch_platform_manifest_digest(ocx.registry, app.repo, app.tag)
    entry = write_root(index_server, f"{unique_repo}/app", app, ocx, app_digest, [key_a.entry])
    sign_key(ocx, key_a, app)
    sign_key(ocx, key_a, leaf)
    home = _home(ocx, tmp_path, index_server)
    _ok(_go(home, "package", "install", "-p", current_platform(), entry.logical_id))
    blobs = home.ocx_home / "blobs"
    assert len(store.list_files(blobs)) == 2
    assert [len(store.accepted(blobs, digest)) for digest in (app_digest, leaf_digest)] == [1, 1]
    registry_guard.deny(home)

    _ok(_go(home, "--offline", "package", "pull", "-p", current_platform(), entry.logical_id))


def test_clean_keeps_the_signature_as_long_as_the_package(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """Listed beside the installed package's manifest, collected with it."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    root = home.ocx_home / "blobs"
    (signature,) = _kept(root, d)
    manifest = _manifest_of(root, signature)
    listing = store.list_file(root, d.leaf_digest)
    blobs = [
        store.data_file(root, digest)
        for digest in [signature, manifest["config"]["digest"], manifest["layers"][0]["digest"]]
    ]

    _ok(_go(home, "clean"))
    assert _kept(root, d) == [signature] and all(p.exists() for p in blobs)

    _ok(_go(home, "package", "uninstall", d.logical))
    _ok(_go(home, "clean"))
    assert not listing.exists() and not any(p.exists() for p in blobs)


@pytest.mark.parametrize("source", ["home", "cache", "registry"])
def test_an_offline_install_keeps_the_signature_it_accepted(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, source: str,
) -> None:
    """Wherever it was found, `ocx clean` leaves it for the next offline check.

    A simplesigning signature, whose manifest names a config the check does not read.
    """
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer = _simplesigned(ocx, d, key_a)
    flags = ("--cache-dir", str(tmp_path / "cache")) if source == "cache" else ()
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, *flags))
    blobs = home.ocx_home / "blobs"
    assert _kept(blobs, d) == [referrer]
    if source == "cache":
        first, home = home, _second_home(home, tmp_path, index_server, "second")
        shutil.copytree(first.ocx_home / "index", home.ocx_home / "index")
    else:
        _drop_packages(home)
        _remove(home.ocx_home / "symlinks")
    if source == "registry":
        listing = store.list_file(blobs, d.leaf_digest)
        for digest in (_manifest_of(blobs, referrer)["config"]["digest"], referrer):
            _remove(store.data_file(blobs, digest).parent)
        listing.unlink()
    else:
        registry_guard.deny(home)

    result = _install(home, d, "--offline", *flags)

    _ok(result)
    assert "could not keep the signature" not in result.stderr, result.stderr
    registry_guard.deny(home)
    _ok(_go(home, "clean"))
    assert store.accepted(home.ocx_home / "blobs", d.leaf_digest) == {referrer}
    _drop_packages(home)
    _ok(_install(home, d, "--offline"))
    assert registry_guard.count == 0, registry_guard.requests


# ──────────────────────────────────────────────────────────────────────────────
# A kept copy never passes on its own
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("where", ["home", "blob-dir", "cache-dir"])
@pytest.mark.parametrize("tamper", ["unlisted-signer", "forged-signature", "changed-bytes"])
def test_a_bad_local_copy_is_refused_when_the_registry_is_unreachable(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, where: str, tamper: str,
) -> None:
    """The local refusal is reported, not the outage."""
    signer = key_b if tamper == "unlisted-signer" else key_a
    d = publish(ocx, unique_repo, tmp_path, index_server, [signer.entry])
    sign_key(ocx, signer, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    root, subject = home.ocx_home / "blobs", d.leaf_digest
    (signature,) = _kept(root, d)
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])
    _ok(_go(home, "index", "update", f"ocx.sh/{d.repository}"))

    flags: list[str] = []
    if where != "home":
        moved = _blob_root(tmp_path, where)
        _copy_signature(root, subject, signature, moved)
        # The home's blobs go too, or a clean copy there serves the bytes the tampered one should.
        for digest in [signature, _manifest_of(root, signature)["layers"][0]["digest"]]:
            _remove(store.data_file(root, digest).parent)
        store.drop_entry(root, subject, signature)
        root, flags = moved, [f"--{where}", str(tmp_path / where)]

    manifest = _manifest_of(root, signature)
    layer = store.data_file(root, manifest["layers"][0]["digest"])
    if tamper == "changed-bytes":
        layer.chmod(0o644)
        layer.write_bytes(layer.read_bytes() + b" ")
    elif tamper == "forged-signature":
        bundle = json.loads(layer.read_bytes())
        forged = bytearray(base64.b64decode(bundle["dsseEnvelope"]["signatures"][0]["sig"]))
        forged[-1] ^= 1
        bundle["dsseEnvelope"]["signatures"][0]["sig"] = base64.b64encode(forged).decode()
        data = json.dumps(bundle).encode()
        registry_dir = _registry_dir(root, subject)
        manifest["layers"][0] = {**manifest["layers"][0], "digest": _put(registry_dir, data), "size": len(data)}
        rewritten = json.dumps(manifest).encode()
        descriptor = _descriptor_of(root, subject, signature)
        store.add_entry(
            registry_dir, subject, {**descriptor, "digest": _put(registry_dir, rewritten), "size": len(rewritten)},
        )
        store.drop_entry(root, subject, signature)
    registry_guard.deny(home)

    result = _offline_pull(home, d, *flags)

    if tamper == "changed-bytes":
        # A blob cache drops a corrupt entry and counts a miss; home and blob directory report the bad digest.
        if where == "cache-dir":
            assert_refused(result, 69, "registry_unavailable")
        else:
            assert_refused(result, 65, "digest_mismatch")
    else:
        assert_refused(result, 77, "publisher_mismatch")


@pytest.mark.parametrize("registry_signature", ["listed", "none"])
def test_a_registry_that_answers_decides_after_a_refused_local_copy(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_signature: str,
) -> None:
    """The home holds an unlisted signer's copy; the registry's listed one passes and is kept beside it."""
    d = _signed_twice(ocx, unique_repo, tmp_path, index_server, key_a, key_b, key_a)
    home = _home(ocx, tmp_path, index_server)
    unlisted = _signature_of(home, tmp_path, index_server, d, key_b, "other")
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])
    _ok(_install(home, d))
    root = home.ocx_home / "blobs"
    (listed,) = _kept(root, d)
    store.drop_entry(root, d.leaf_digest, listed)
    other_root, copied = unlisted
    _copy_signature(other_root, d.leaf_digest, copied, root)
    if registry_signature == "none":
        for digest, _ in _signature_referrers(ocx, d):
            delete_manifest(ocx.registry, d.pkg.repo, digest)

    result = _offline_pull(home, d)

    if registry_signature == "listed":
        _ok(result)
        assert _kept(root, d) == sorted([copied, listed])
    else:
        assert_refused(result, 79, "no_signatures_found")


@pytest.mark.skipif(sys.platform == "win32" or os.geteuid() == 0, reason="needs read bits that are enforced")
def test_an_unreadable_local_place_is_not_the_reported_refusal(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """A blob directory whose list cannot be read judged nothing, so the unreachable registry is the answer."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    root = home.ocx_home / "blobs"
    (signature,) = _kept(root, d)
    _copy_signature(root, d.leaf_digest, signature, tmp_path / "blob-dir")
    closed = store.list_file(tmp_path / "blob-dir", d.leaf_digest)
    store.drop_entry(root, d.leaf_digest, signature)
    registry_guard.deny(home)

    closed.chmod(0o000)
    try:
        result = _offline_pull(home, d, "--blob-dir", str(tmp_path / "blob-dir"))
    finally:
        closed.chmod(0o644)

    assert_refused(result, 69, "registry_unavailable")


@pytest.mark.parametrize(("junk", "good"), [("blob-dir", "home"), ("home", "blob-dir"), ("cache-dir", "home")])
def test_junk_in_one_place_does_not_hide_a_signature_in_another(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, junk: str, good: str,
) -> None:
    """Each place has its own examination limit."""
    d = _signed_twice(ocx, unique_repo, tmp_path, index_server, key_a, key_b, key_a)
    home = _home(ocx, tmp_path, index_server)
    unlisted = _signature_of(home, tmp_path, index_server, d, key_b, "other")
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])
    _ok(_install(home, d))
    root = home.ocx_home / "blobs"
    (listed,) = _kept(root, d)
    other_root, other = unlisted

    flags: list[str] = []
    if junk == "home":
        _junk(other_root, d.leaf_digest, other, root, listed)
    else:
        _junk(other_root, d.leaf_digest, other, _blob_root(tmp_path, junk), listed)
        flags = [f"--{junk}", str(tmp_path / junk)]
    if good == "blob-dir":
        _copy_signature(root, d.leaf_digest, listed, tmp_path / good)
        store.drop_entry(root, d.leaf_digest, listed)
        flags = [*flags, "--blob-dir", str(tmp_path / good)]
    registry_guard.deny(home)

    _ok(_offline_pull(home, d, *flags))
    assert registry_guard.count == 0, registry_guard.requests


@pytest.mark.parametrize("listed", [True, False], ids=["listed", "unlisted"])
def test_the_cache_carries_the_signature_to_a_second_home(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, listed: bool,
) -> None:
    """A cache holding only an unlisted signer refuses."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, "--cache-dir", str(cache)))
    assert len(_kept(cache / "blobs", d)) == 1

    second = _second_home(home, tmp_path, index_server, "second")
    shutil.copytree(home.ocx_home / "index", second.ocx_home / "index")
    if not listed:
        (root,) = [
            p for p in (second.ocx_home / "index").rglob("pkg.json") if p.parent.name == unique_repo
        ]
        saved = json.loads(root.read_text())
        saved["publishers"] = [key_b.entry]
        root.chmod(0o644)
        root.write_text(json.dumps(saved))
    registry_guard.deny(second)

    result = _go(
        second, "--offline", "--cache-dir", str(cache),
        "package", "install", "-p", current_platform(), d.logical,
    )

    if listed:
        _ok(result)
        assert registry_guard.count == 0, registry_guard.requests
    else:
        assert_refused(result, 77, "publisher_mismatch")


def _prune_old_signature(home: OcxRunner, cache: Path, signature: Path, between: Callable[[], None]) -> None:
    """Dates the cached signature back 60 days, then prunes what was unused for 30 after `between`."""
    old = time.time() - 60 * 24 * 60 * 60
    os.utime(signature, (old, old))
    between()
    _ok(_go(home, "--cache-dir", str(cache), "cache", "prune", "--max-age", "30d"))


def test_an_online_install_keeps_the_cached_signature_from_a_prune_by_age(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """The check asks the registry, yet the cached copy counts as used."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, "--cache-dir", str(cache)))
    (digest,) = _kept(cache / "blobs", d)
    signature = store.data_file(cache / "blobs", digest)
    second = _second_home(home, tmp_path, index_server, "second")

    _prune_old_signature(
        home, cache, signature, lambda: _ok(_install(second, d, "--cache-dir", str(cache))),
    )

    assert signature.exists()


def test_a_pruned_signature_refuses_offline_until_an_online_install_brings_it_back(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """The prune leaves the list entry, which then names nothing and passes nobody."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    flags = ("--cache-dir", str(cache))
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, *flags))
    (digest,) = _kept(cache / "blobs", d)
    signature = store.data_file(cache / "blobs", digest)

    def offline(name: str) -> tuple[OcxRunner, subprocess.CompletedProcess[str]]:
        fresh = _second_home(home, tmp_path, index_server, name)
        shutil.copytree(home.ocx_home / "index", fresh.ocx_home / "index")
        registry_guard.deny(fresh)
        return fresh, _install(fresh, d, "--offline", *flags)

    _prune_old_signature(home, cache, signature, lambda: None)
    assert _kept(cache / "blobs", d) == [digest] and not signature.exists()
    refused, result = offline("refused")
    assert result.returncode == 69, result.stderr
    assert not list((refused.ocx_home / "packages").rglob("content"))

    _ok(_install(_second_home(home, tmp_path, index_server, "online"), d, *flags))
    assert signature.exists()
    registry_guard.reset()
    _ok(offline("passes")[1])
    assert registry_guard.count == 0, registry_guard.requests


# ──────────────────────────────────────────────────────────────────────────────
# Keeping a signature never breaks a command
# ──────────────────────────────────────────────────────────────────────────────


def test_a_signature_that_cannot_be_kept_is_a_warning(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """A directory where the list belongs makes the write fail."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    assert len(_kept(home.ocx_home / "blobs", d)) == 1
    store.block_list(home.ocx_home / "blobs", d.leaf_digest)
    _drop_packages(home)

    result = _install(home, d)

    _ok(result)
    assert "could not keep the signature" in result.stderr, result.stderr


@pytest.mark.skipif(sys.platform == "win32" or os.geteuid() == 0, reason="needs write bits that are enforced")
def test_a_read_only_home_without_a_kept_signature_still_runs(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """A read-only home that lost its kept signature and its index still runs its tools."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    project = pinned._locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    _ok(_go(home, "pull", cwd=project))
    assert len(_kept(home.ocx_home / "blobs", d)) == 1
    _writable(home.ocx_home)
    store.list_file(home.ocx_home / "blobs", d.leaf_digest).unlink()
    _remove(home.ocx_home / "index")

    subprocess.run(["chmod", "-R", "a-w", str(home.ocx_home)], check=True)
    try:
        result = _go(home, "exec", "--", "hello", cwd=project)
    finally:
        _writable(home.ocx_home)

    _ok(result)


def test_a_signature_with_a_config_of_its_own_is_kept(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """A referrer manifest whose config is not `{}`; the check never reads it, so keeping fetches it."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    ((original, manifest),) = _signature_referrers(ocx, d)
    config = b'{"architecture":""}'
    manifest["config"] = {
        "mediaType": "application/vnd.oci.image.config.v1+json",
        "digest": push_blob(ocx.registry, d.pkg.repo, config),
        "size": len(config),
    }
    rewritten, _ = push_manifest(ocx.registry, d.pkg.repo, manifest)
    delete_manifest(ocx.registry, d.pkg.repo, original)
    home = _home(ocx, tmp_path, index_server)

    result = _install(home, d)

    _ok(result)
    assert "could not keep the signature" not in result.stderr, result.stderr
    assert _kept(home.ocx_home / "blobs", d) == [rewritten]
    assert store.data_file(home.ocx_home / "blobs", manifest["config"]["digest"]).read_bytes() == config
    registry_guard.deny(home)
    _ok(_offline_pull(home, d))
    assert registry_guard.count == 0, registry_guard.requests


# ──────────────────────────────────────────────────────────────────────────────
# An export carries the signer list
# ──────────────────────────────────────────────────────────────────────────────


def _export(runner: OcxRunner, out: Path, *args: str, flags: tuple[str, ...] = ()) -> subprocess.CompletedProcess[str]:
    return _go(runner, *flags, "package", "export", "-o", str(out), "-p", current_platform(), *args)


def _import(runner: OcxRunner, export: Path, *names: str) -> subprocess.CompletedProcess[str]:
    return _go(runner, "package", "import", "-p", current_platform(), str(export), *names)


def _export_root(export: Path, repository: str) -> dict | None:
    namespace, name = repository.rsplit("/", 1)
    roots = [p for p in (export / "index").rglob(f"{name}.json") if p.parent.name == namespace]
    return json.loads(roots[0].read_text()) if roots else None


def _home_list(runner: OcxRunner, repository: str) -> object:
    """The signer list the home's own index holds, `None` when it holds none."""
    namespace, name = repository.rsplit("/", 1)
    roots = [p for p in (runner.ocx_home / "index").rglob(f"{name}.json") if p.parent.name == namespace]
    return json.loads(roots[0].read_text()).get("publishers") if roots else None


def _in_place(
    runner: OcxRunner, export: Path, *args: str, offline: bool = True,
) -> subprocess.CompletedProcess[str]:
    return _go(
        runner, *(["--offline"] if offline else []),
        "--index", str(export / "index"), "--blob-dir", str(export / "blobs"),
        "package", "pull", "-p", current_platform(), *args,
    )


@pytest.mark.parametrize("named", ["tag", "digest", "lock"])
def test_an_export_carries_the_signer_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, named: str,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    export = tmp_path / "export"

    if named == "lock":
        project = pinned._locked_project(ocx, tmp_path, d)
        result = _go(ocx, "export", "-o", str(export), cwd=project)
    else:
        result = _export(ocx, export, d.logical if named == "tag" else pinned._pin(d))

    _ok(result)
    root = _export_root(export, d.repository)
    assert root is not None and root["publishers"] == [key_a.entry], root
    assert list(root["tags"]) == (["1.0.0"] if named == "tag" else [])


def test_an_export_without_a_list_writes_no_extra_root(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server)
    _ok(_export(ocx, tmp_path / "tagged", d.logical))
    _ok(_export(ocx, tmp_path / "digest", pinned._pin(d)))

    assert "publishers" not in _export_root(tmp_path / "tagged", d.repository)
    assert not (tmp_path / "digest" / "index").exists()


@pytest.mark.parametrize("flag", ["--frozen", "--offline"])
def test_an_export_writes_the_list_it_learned_and_warns_when_it_could_not(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, flag: str,
) -> None:
    """The home's saved root has no list: `--frozen` fetches it without saving, `--offline` cannot."""
    d = publish(ocx, unique_repo, tmp_path, index_server, None)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_a.entry])
    export = tmp_path / "export"
    # A frozen export first: an install keeps no layer blobs, so an offline export reads them from this one.
    warm = tmp_path / "warm"
    _ok(_export(home, warm, d.logical, "--no-referrers", flags=("--frozen",)))

    result = _export(home, export, d.logical, "--no-referrers", flags=(flag, "--blob-dir", str(warm / "blobs")))

    _ok(result)
    assert _home_list(home, d.repository) is None
    if flag == "--frozen":
        assert _export_root(export, d.repository)["publishers"] == [key_a.entry]
    else:
        assert "publishers" not in _export_root(export, d.repository)
        assert d.repository in result.stderr and "ocx index update" in result.stderr, result.stderr


def test_an_export_refuses_two_lists_with_no_common_entry(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [key_b.entry])

    result = _export(home, tmp_path / "export", d.logical, flags=("--remote",))

    assert_refused(result, 77, "publisher_mismatch")


# ──────────────────────────────────────────────────────────────────────────────
# An import, and an export used in place, check against it
# ──────────────────────────────────────────────────────────────────────────────

#: case -> (who signs, exit code, error slug)
SIGNED = {"good": ("a", 0, None), "wrong": ("b", 77, "publisher_mismatch"), "unsigned": (None, 79, "no_signatures_found")}


def _exported_case(
    case: str, ocx: OcxRunner, repo: str, tmp_path: Path, server, a: Key, b: Key,
) -> tuple[Declared, Path, int, str | None]:
    """A package listing `a`, signed as `case` says, exported from the publisher's home."""
    signer, code, slug = SIGNED[case]
    d = publish(ocx, repo, tmp_path, server, [a.entry])
    if signer is not None:
        sign_key(ocx, {"a": a, "b": b}[signer], d.pkg)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    return d, export, code, slug


@pytest.mark.parametrize("case", list(SIGNED))
@pytest.mark.parametrize("how", ["import", "in-place"])
def test_the_carried_list_is_checked_without_a_network(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, how: str, case: str,
) -> None:
    d, export, code, slug = _exported_case(case, ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    consumer = _home(ocx, tmp_path, index_server)
    registry_guard.deny(consumer)
    # In place, only the registry can tell "nobody signed this" from "the signatures are not here".
    if how == "in-place" and case == "unsigned":
        code, slug = 75, "registry_transient"

    result = _import(consumer, export) if how == "import" else _in_place(consumer, export, d.logical)

    if slug is None:
        _ok(result)
    else:
        assert_refused(result, code, slug)
    if how == "import" or slug is None:
        assert registry_guard.count == 0, registry_guard.requests
    assert _home_list(consumer, d.repository) is None, "the export's list is never saved"


def test_a_project_import_checks_the_carried_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_b, d.pkg)
    project = pinned._locked_project(ocx, tmp_path, d)
    export = tmp_path / "export"
    _ok(_go(ocx, "export", "-o", str(export), cwd=project))
    consumer = _home(ocx, tmp_path, index_server)
    registry_guard.deny(consumer)

    assert_refused(_go(consumer, "import", str(export), cwd=project), 77, "publisher_mismatch")
    refused = _import(consumer, export)
    assert refused.returncode != 0 and "ocx import" in refused.stdout + refused.stderr, refused.stdout


def test_a_listed_dependency_is_checked_on_import(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """The app is signed; its listed dependency is not."""
    (tmp_path / "leaf").mkdir()
    (tmp_path / "app").mkdir()
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path / "leaf", index=False)
    configure(ocx, index_server)
    leaf_digest = fetch_platform_manifest_digest(ocx.registry, leaf.repo, leaf.tag)
    write_root(index_server, f"{unique_repo}/leaf", leaf, ocx, leaf_digest, [key_a.entry])
    app = make_package(
        ocx, f"{unique_repo}_app", "1.0.0", tmp_path / "app", index=False,
        dependencies=[{"identifier": f"ocx.sh/{unique_repo}/leaf:1.0.0@{leaf_digest}", "visibility": "public"}],
    )
    app_digest = fetch_platform_manifest_digest(ocx.registry, app.repo, app.tag)
    entry = write_root(index_server, f"{unique_repo}/app", app, ocx, app_digest, [key_a.entry])
    sign_key(ocx, key_a, app)
    export = tmp_path / "export"
    _ok(_export(ocx, export, entry.logical_id))
    consumer = _home(ocx, tmp_path, index_server)
    registry_guard.deny(consumer)

    result = _import(consumer, export, entry.logical_id)

    assert_refused(result, 79, "no_signatures_found")
    assert f"{unique_repo}/leaf" in result.stdout + result.stderr


@pytest.mark.parametrize("case", ["good", "wrong"])
def test_a_signature_carried_for_unpacked_content_is_checked_when_it_is_unpacked_again(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, case: str,
) -> None:
    """The import unpacks nothing, so it checks nothing and only keeps the signature."""
    d, export, code, slug = _exported_case(case, ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    consumer = _home(ocx, tmp_path, index_server)
    _ok(_go(consumer, "package", "install", "--no-verify", "-p", current_platform(), d.logical))
    _ok(_import(consumer, export))
    blobs = consumer.ocx_home / "blobs"
    assert bool(_kept(blobs, d)) == (case != "unsigned")
    if case != "unsigned":
        assert not store.accepted(blobs, d.leaf_digest), "positive control: no check accepted the signature"
    registry_guard.deny(consumer)

    result = _offline_pull(consumer, d)

    if slug is None:
        _ok(result)
    else:
        assert_refused(result, code, slug)


def test_an_import_without_a_list_warns(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server,
) -> None:
    """Only while it unpacks: a second import of held content checks nothing, so it says nothing."""
    d = publish(ocx, unique_repo, tmp_path, index_server)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    consumer = _home(ocx, tmp_path, index_server)

    for expected in (1, 0):
        result = _import(consumer, export)
        _ok(result)
        assert len(pinned._unknown_warnings(result)) == expected, result.stderr


def _widened_export(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, a: Key, b: Key,
) -> tuple[Declared, Path]:
    """Exported while the index listed `a` and `b`, signed by `b`; the index then lists `a` alone."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [a.entry, b.entry])
    sign_key(ocx, b, d.pkg)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    write_root(index_server, d.repository, d.pkg, ocx, d.leaf_digest, [a.entry])
    return d, export


def test_the_home_list_wins_over_the_exports(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d, export = _widened_export(ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    consumer = _home(ocx, tmp_path, index_server)
    _ok(_go(consumer, "index", "update", f"ocx.sh/{d.repository}"))

    result = _import(consumer, export)

    assert_refused(result, 77, "publisher_mismatch")
    assert _home_list(consumer, d.repository) == [key_a.entry]


def test_a_package_unpacked_in_place_is_checked_on_demand_against_the_homes_own_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    """The export's list let the signer pass; a later run repeats no check, `ocx package verify` does."""
    d, export = _widened_export(ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    consumer = _home(ocx, tmp_path, index_server)
    _ok(_in_place(consumer, export, d.logical))

    _ok(_go(consumer, "package", "exec", "-p", current_platform(), d.logical, "--", "hello"))

    _ok(_go(consumer, "index", "update", f"ocx.sh/{d.repository}"))
    result = _go(consumer, "package", "verify", "-p", current_platform(), d.logical)
    assert_refused(result, 77, "publisher_mismatch")


@pytest.mark.parametrize("how", ["import", "in-place", "in-place-online"])
def test_required_does_not_accept_the_exports_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, how: str,
) -> None:
    d, export, _, _ = _exported_case("good", ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    consumer = _home(ocx, tmp_path, index_server, signatures="required")

    # The export names the real `ocx.sh`, which a test never dials.
    registry_guard.deny(consumer)

    if how == "import":
        result = _import(consumer, export)
    else:
        result = _in_place(consumer, export, d.logical, offline=how == "in-place")

    assert_refused(result, 81, "publishers_required")
    assert "ocx index update" in result.stdout + result.stderr


# ──────────────────────────────────────────────────────────────────────────────
# An import keeps what the export carries
# ──────────────────────────────────────────────────────────────────────────────

_PREDICATE = b'{"bomFormat":"CycloneDX","specVersion":"1.6","components":[{"type":"library","name":"honest-lib"}]}'


def _attested(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key: Key,
) -> tuple[Declared, str]:
    """A listed, attested and signed package; returns it and a referrer pushed onto its attestation."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key.entry])
    predicate = tmp_path / "sbom.cdx.json"
    predicate.write_bytes(_PREDICATE)
    attest_key(ocx, key, d.pkg, predicate)
    ((attestation, manifest),) = _signature_referrers(ocx, d)
    size = len(json.dumps(manifest).encode())
    nested = {
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "artifactType": "application/vnd.example.note",
        "config": {
            "mediaType": "application/vnd.oci.empty.v1+json",
            "digest": push_blob(ocx.registry, d.pkg.repo, b"{}"), "size": 2,
        },
        "layers": [],
        "subject": {"mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": attestation, "size": size},
    }
    nested_digest, _ = push_manifest(ocx.registry, d.pkg.repo, nested)
    sign_key(ocx, key, d.pkg)
    return d, nested_digest


@pytest.mark.parametrize("policy", [True, False], ids=["policy", "no-policy"])
def test_an_imported_sbom_is_printed_offline(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, policy: bool,
) -> None:
    d, nested = _attested(ocx, unique_repo, tmp_path, index_server, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    signers = json.dumps(key_a.pem)
    text = f'[[trust.policy]]\nscope = "ocx.sh/*"\nsigners = [{{ kind = "key", key_pem = {signers} }}]\n'
    consumer = _home(ocx, tmp_path, index_server, policy=text if policy else "")
    registry_guard.deny(consumer)
    _ok(_import(consumer, export))
    shutil.rmtree(export)

    result = _go(consumer, "--offline", "package", "sbom", "-p", current_platform(), d.logical)

    _ok(result)
    report = json.loads(result.stdout)
    assert report["verification"] == ("verified" if policy else "unverified"), report
    assert registry_guard.count == 0, registry_guard.requests
    assert store.has_data(consumer.ocx_home / "blobs", nested), "a referrer of a referrer is kept"


def test_clean_keeps_carried_referrers_as_long_as_the_package(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """The home already held the package, which changes nothing."""
    d, nested = _attested(ocx, unique_repo, tmp_path, index_server, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    consumer = _home(ocx, tmp_path, index_server)
    _ok(_install(consumer, d))
    _ok(_import(consumer, export))
    blobs = consumer.ocx_home / "blobs"
    lists = store.list_files(blobs)
    carried = store.listed(blobs, d.leaf_digest)
    (attestation,) = [digest for digest in carried if nested in store.listed(blobs, digest)]

    def held() -> bool:
        return all(store.has_data(blobs, digest) for digest in [*carried, nested])

    assert len(carried) > 1 and held(), carried

    _ok(_go(consumer, "clean"))
    assert store.list_files(blobs) == lists and held()
    assert store.listed(blobs, d.leaf_digest) == carried and store.listed(blobs, attestation) == {nested}

    _ok(_go(consumer, "package", "uninstall", d.logical))
    _ok(_go(consumer, "clean"))
    assert not any(p.exists() for p in lists)
    assert not any(store.has_data(blobs, digest) for digest in [*carried, nested])


# ──────────────────────────────────────────────────────────────────────────────
# A simplesigning signature on a referrer manifest
# ──────────────────────────────────────────────────────────────────────────────


def _simplesigned(ocx: OcxRunner, d: Declared, key: Key) -> str:
    """Sign as a `.sig` cosign tag, then hang it on a referrer manifest as `cosign --registry-referrers-mode=oci-1-1` does."""
    signed = ocx.run(
        "package", "sign", "--platform", current_platform(), "--signature-format", "simplesigning",
        "--key", str(key.private), d.pkg.short, check=False, env_overlay={"OCX_KEY_PASSWORD": trust.KEY_PASSWORD},
    )
    assert signed.returncode == 0, signed.stderr
    tag = d.leaf_digest.replace(":", "-") + ".sig"
    original = fetch_manifest_digest(ocx.registry, d.pkg.repo, tag)
    manifest = get_manifest(ocx.registry, d.pkg.repo, original)
    subject, _ = fetch_manifest_raw(ocx.registry, d.pkg.repo, d.leaf_digest)
    manifest["artifactType"] = "application/vnd.dev.cosign.artifact.sig.v1+json"
    manifest["subject"] = {
        "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": d.leaf_digest, "size": len(subject),
    }
    referrer, _ = push_manifest(ocx.registry, d.pkg.repo, manifest)
    delete_manifest(ocx.registry, d.pkg.repo, original)
    return referrer


@pytest.mark.parametrize("dropped", ["clean", "uninstall"])
def test_a_simplesigning_referrer_kept_by_an_install_passes_offline(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, dropped: str,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer = _simplesigned(ocx, d, key_a)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    blobs = home.ocx_home / "blobs"
    assert _kept(blobs, d) == [referrer] and store.accepted(blobs, d.leaf_digest) == {referrer}
    if dropped == "uninstall":
        _ok(_go(home, "package", "uninstall", d.logical))
    else:
        _ok(_go(home, "clean"))
    registry_guard.deny(home)

    _ok(_offline_pull(home, d) if dropped == "clean" else _go(
        home, "--offline", "package", "install", "-p", current_platform(), d.logical,
    ))
    assert registry_guard.count == 0, registry_guard.requests


def test_an_imported_simplesigning_referrer_passes_offline(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer = _simplesigned(ocx, d, key_a)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    consumer = _home(ocx, tmp_path, index_server)
    _ok(_import(consumer, export))
    shutil.rmtree(export)
    blobs = consumer.ocx_home / "blobs"
    assert _kept(blobs, d) == [referrer] and store.accepted(blobs, d.leaf_digest) == {referrer}
    _ok(_go(consumer, "index", "update", f"ocx.sh/{d.repository}"))
    registry_guard.deny(consumer)

    _ok(_go(consumer, "--offline", "package", "install", "-p", current_platform(), d.logical))
    assert registry_guard.count == 0, registry_guard.requests


# ──────────────────────────────────────────────────────────────────────────────
# An index inside an export, named another way
# ──────────────────────────────────────────────────────────────────────────────


@pytest.mark.parametrize("signatures", [None, "required"])
@pytest.mark.parametrize("named", ["dot", "symlink"])
def test_an_export_index_named_indirectly_is_still_an_export(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
    named: str, signatures: str | None,
) -> None:
    d, export, _, _ = _exported_case("good", ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    consumer = _home(ocx, tmp_path, index_server, signatures=signatures)
    index, cwd = ".", export / "index"
    if named == "symlink":
        link = tmp_path / "linked-index"
        link.symlink_to(export / "index", target_is_directory=True)
        index, cwd = str(link), tmp_path

    result = _go(
        consumer, "--offline", "--index", index, "--blob-dir", str(export / "blobs"),
        "package", "pull", "-p", current_platform(), d.logical, cwd=cwd,
    )

    if signatures == "required":
        assert_refused(result, 81, "publishers_required")
    else:
        _ok(result)


# ──────────────────────────────────────────────────────────────────────────────
# What is said aloud, and the limits of keeping and reading
# ──────────────────────────────────────────────────────────────────────────────


def _key_policy(key: Key) -> str:
    return f'[[trust.policy]]\nscope = "ocx.sh/*"\nsigners = [{{ kind = "key", key_pem = {json.dumps(key.pem)} }}]\n'


def test_an_unknown_list_is_said_although_a_policy_covers_the_package(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d, export, _, _ = _exported_case("good", ocx, unique_repo, tmp_path, index_server, key_a, key_a)
    root_file = next(p for p in (export / "index").rglob("pkg.json"))
    root = json.loads(root_file.read_text())
    root.pop("publishers")
    root_file.write_text(json.dumps(root))
    consumer = _home(ocx, tmp_path, index_server, policy=_key_policy(key_a))

    result = _in_place(consumer, export, d.logical)

    _ok(result)
    (warning,) = pinned._unknown_warnings(result)
    assert d.repository in warning and "publisher check did not run" in warning, warning
    assert "without a signature check" not in warning, warning


@pytest.mark.parametrize("command", ["pull", "verify"])
def test_a_local_place_that_cannot_be_read_is_named(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, command: str,
) -> None:
    """A directory where the list belongs; the registry then answers."""
    d, export, _, _ = _exported_case("good", ocx, unique_repo, tmp_path, index_server, key_a, key_a)
    blobs = tmp_path / "unreadable"
    shutil.copytree(export / "blobs", blobs)
    listing = store.block_list(blobs, d.leaf_digest)
    consumer = _home(ocx, tmp_path, index_server)
    _ok(_go(consumer, "index", "update", f"ocx.sh/{d.repository}"))

    if command == "pull":
        result = _go(
            consumer, "--offline", "--index", str(export / "index"), "--blob-dir", str(blobs),
            "--blob-dir", str(export / "blobs"), "package", "pull", "-p", current_platform(), d.logical,
        )
    else:
        result = _go(
            consumer, "--offline", "--blob-dir", str(blobs),
            "package", "verify", "-p", current_platform(), d.logical,
        )

    _ok(result)
    assert f"referrer list '{listing}' ignored" in result.stderr, result.stderr


def test_an_unreadable_home_is_warned_about_once(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """The home is read for accepted and for carried signatures; the registry then answers."""
    d, export, _, _ = _exported_case("good", ocx, unique_repo, tmp_path, index_server, key_a, key_a)
    consumer = _home(ocx, tmp_path, index_server)
    listing = store.list_file(export / "blobs", d.leaf_digest)
    kept = Path(consumer.env["OCX_HOME"]) / "blobs" / listing.relative_to(export / "blobs")
    listing.parent.chmod(0o755)
    listing.unlink()
    kept.mkdir(parents=True)
    _ok(_go(consumer, "index", "update", d.logical))

    result = _go(
        consumer, "--offline", "--blob-dir", str(export / "blobs"),
        "package", "pull", "-p", current_platform(), d.logical,
    )

    _ok(result)
    assert result.stderr.count(f"referrer list '{kept}' ignored") == 1, result.stderr


def test_required_in_an_export_in_place_says_to_import(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d, export, _, _ = _exported_case("good", ocx, unique_repo, tmp_path, index_server, key_a, key_a)
    consumer = _home(ocx, tmp_path, index_server, signatures="required")

    result = _in_place(consumer, export, d.logical)

    assert_refused(result, 81, "publishers_required")
    message = json.loads(result.stdout)["error"]["message"]
    assert "used in place does not count" in message and "import the export" in message, message
    assert f"ocx index update {d.repository}" in message, message


def test_a_signature_a_deferred_run_cannot_keep_is_a_warning(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """The first run unpacks; a directory where the list belongs makes the write fail."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    project = pinned._locked_project(ocx, tmp_path, d)
    home = _home(ocx, tmp_path, index_server)
    _ok(_go(home, "env", "--lazy-mode", "always", cwd=project))
    store.block_list(home.ocx_home / "blobs", d.leaf_digest)

    result = _go(home, "launcher", "shim", pinned._pin(d), "--", "hello")

    _ok(result)
    assert "could not keep the signature" in result.stderr, result.stderr


def test_a_cache_that_cannot_be_written_still_leaves_the_signature_in_the_home(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    (cache / "blobs").mkdir(parents=True)
    # Where the cache would keep this registry's blobs.
    (cache / "blobs" / "ocx.sh").write_bytes(b"")
    home = _home(ocx, tmp_path, index_server)

    result = _install(home, d, "--cache-dir", str(cache))

    _ok(result)
    assert len(_kept(home.ocx_home / "blobs", d)) == 1
    assert "could not keep the signature" in result.stderr, result.stderr


def test_a_read_only_cache_gets_no_signature(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    """The home keeps it, and nothing is said."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    (cache / "blobs").mkdir(parents=True)
    home = _home(ocx, tmp_path, index_server)
    with (home.ocx_home / "config.toml").open("a", encoding="utf-8") as config:
        config.write("\n[cache]\nread_only = true\n")

    result = _install(home, d, "--cache-dir", str(cache))

    _ok(result)
    assert len(_kept(home.ocx_home / "blobs", d)) == 1
    assert [p.name for p in cache.rglob("*")] == ["blobs"]
    assert "could not keep the signature" not in result.stderr, result.stderr


@pytest.mark.parametrize("layers", [16, 17])
def test_a_signature_with_too_many_layers_is_not_kept(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, layers: int,
) -> None:
    """A simplesigning manifest carries one signature per layer; the first is the good one."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer = _simplesigned(ocx, d, key_a)
    manifest = get_manifest(ocx.registry, d.pkg.repo, referrer)
    for number in range(layers - len(manifest["layers"])):
        data = f"extra {number}".encode()
        manifest["layers"].append({
            "mediaType": "application/octet-stream",
            "digest": push_blob(ocx.registry, d.pkg.repo, data), "size": len(data),
        })
    rewritten, _ = push_manifest(ocx.registry, d.pkg.repo, manifest)
    if rewritten != referrer:
        delete_manifest(ocx.registry, d.pkg.repo, referrer)
    home = _home(ocx, tmp_path, index_server)

    result = _install(home, d)

    _ok(result)
    assert len(_kept(home.ocx_home / "blobs", d)) == (1 if layers == 16 else 0), result.stderr


@pytest.mark.parametrize("junk", [255, 256])
def test_the_cache_listing_stops_at_256_names(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, junk: int,
) -> None:
    """With the real one, 256 entries are read in full and a 257th is reported."""
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    sign_key(ocx, key_a, d.pkg)
    cache = tmp_path / "cache"
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d, "--cache-dir", str(cache)))
    blobs = cache / "blobs"
    (real,) = _kept(blobs, d)
    # Only an entry whose manifest and data are there counts, so the junk is copies of the real signature.
    _copies(blobs, d.leaf_digest, real, blobs, junk, lambda copy: copy != real)
    assert len(_kept(blobs, d)) == junk + 1
    second = _second_home(home, tmp_path, index_server, "second")
    shutil.copytree(home.ocx_home / "index", second.ocx_home / "index")
    registry_guard.deny(second)

    result = _go(
        second, "--offline", "--cache-dir", str(cache),
        "package", "install", "-p", current_platform(), d.logical,
    )

    _ok(result)
    warned = "more than 256 accepted referrers" in result.stderr
    assert warned == (junk == 256), result.stderr
