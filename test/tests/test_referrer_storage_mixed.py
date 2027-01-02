# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Mixed and partial signature sets: Referrers API entries beside cosign tags, and places that hold only a part.

Design record: ``.claude/artifacts/adr_referrer_storage.md``. Key signers only, so no Sigstore stack is needed.
"""
from __future__ import annotations

import json
import subprocess
from dataclasses import dataclass
from pathlib import Path

import pytest

from src import referrer_storage as store
from src import registry_guard as registry_guard_mod
from src.helpers import make_package
from src.registry import (
    delete_manifest,
    fetch_manifest_digest,
    fetch_platform_manifest_digest,
)
from src.runner import OcxRunner, PackageInfo, current_platform
from tests import test_publisher_trust as trust
from tests.test_publisher_trust import (
    KEY_PASSWORD,
    Declared,
    Key,
    _make_key,
    assert_refused,
    attest_key,
    publish,
    sign_key,
    write_root,
)
from tests.test_publisher_trust_offline import (
    _export,
    _import,
    _install,
    _ok,
    _second_home,
    _simplesigned,
)
from tests.test_publisher_trust_pinned import _go, _home

index_server, key_a, key_b = trust.index_server, trust.key_a, trust.key_b

pytestmark = pytest.mark.command(
    "install", "package_verify", "package_sbom", "package_export", "package_import"
)

PREDICATE = b'{"bomFormat":"CycloneDX","specVersion":"1.6","components":[{"type":"library","name":"mixed"}]}'


@pytest.fixture()
def key_c(tmp_path: Path) -> Key:
    return _make_key(tmp_path / "key_c")


@pytest.fixture(params=["referrers-api", "fallback-tag"])
def either(request: pytest.FixtureRequest, ocx: OcxRunner) -> OcxRunner:
    """The publisher on a registry with the Referrers API, and on one that only has the fallback tag."""
    if request.param == "referrers-api":
        return ocx
    return OcxRunner(ocx.binary, ocx.ocx_home, request.getfixturevalue("legacy_registry"))


# ──────────────────────────────────────────────────────────────────────────────
# Helpers
# ──────────────────────────────────────────────────────────────────────────────


def sign_tag(ocx: OcxRunner, key: Key, pkg: PackageInfo) -> str:
    """Sign into the `.sig` tag only; returns the digest the tag then names."""
    result = ocx.run(
        "package", "sign", "--platform", current_platform(), "--signature-format", "simplesigning",
        "--key", str(key.private), pkg.short, check=False, env_overlay={"OCX_KEY_PASSWORD": KEY_PASSWORD},
    )
    assert result.returncode == 0, result.stderr
    leaf = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    return fetch_manifest_digest(ocx.registry, pkg.repo, store.cosign_tag(leaf, "sig"))


def bundle(ocx: OcxRunner, key: Key, d: Declared) -> tuple[str, str]:
    """Sign as a bundle referrer; returns the new referrer and the blob holding its signature."""
    before = _referrer_digests(ocx, d)
    sign_key(ocx, key, d.pkg)
    after = store.registry_referrers(ocx.registry, d.pkg.repo, d.leaf_digest)
    (new,) = set(after) - before
    return new, after[new]["layers"][0]["digest"]


def _referrer_digests(ocx: OcxRunner, d: Declared) -> set[str]:
    try:
        return set(store.registry_referrers(ocx.registry, d.pkg.repo, d.leaf_digest))
    except RuntimeError:  # no fallback tag before the first referrer
        return set()


def offline(
    home: OcxRunner, d: Declared, command: str, *flags: str,
) -> subprocess.CompletedProcess[str]:
    return _go(home, "--offline", *flags, "package", command, "-p", current_platform(), d.logical)


def list_signers(ocx: OcxRunner, server, home: OcxRunner, d: Declared, *keys: Key) -> None:
    """Make `keys` the index's signer list and save it in `home`."""
    write_root(server, d.repository, d.pkg, ocx, d.leaf_digest, [k.entry for k in keys])
    _ok(_go(home, "index", "update", f"ocx.sh/{d.repository}"))


@dataclass
class Three:
    """A package with bundles by three keys, of which the index lists one."""

    d: Declared
    keys: list[Key]  # listed first
    listed: Key
    other: Key
    referrer: str  # the listed key's
    blobs: list[str]  # listed first
    referrers: set[str]


def _three(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, server, keys: list[Key],
) -> Three:
    """The listed key is the one whose signature sorts first, so both others sort after it."""
    d = publish(ocx, unique_repo, tmp_path, server, [keys[0].entry])
    signed = sorted(((bundle(ocx, key, d), key) for key in keys), key=lambda item: item[0][0])
    (first, _), listed = signed[0]
    write_root(server, d.repository, d.pkg, ocx, d.leaf_digest, [listed.entry])
    return Three(
        d, [k for _, k in signed], listed, signed[1][1], first,
        [blob for (_, blob), _ in signed], {referrer for (referrer, _), _ in signed},
    )


def _tag_requests(lines: list[str], d: Declared, kind: str) -> list[str]:
    return [line for line in lines if f"/manifests/{store.cosign_tag(d.leaf_digest, kind)}" in line]


def _listing_requests(lines: list[str], d: Declared) -> list[str]:
    """Requests for the referrers of the platform manifest, by API or fallback tag."""
    fallback = d.leaf_digest.replace(":", "-")
    return [
        line for line in lines
        if f"/referrers/{d.leaf_digest}" in line or f"/manifests/{fallback} " in line
    ]


# ──────────────────────────────────────────────────────────────────────────────
# What an online install keeps
# ──────────────────────────────────────────────────────────────────────────────


def test_an_install_keeps_only_the_bundle_it_accepted_and_never_asks_for_the_sig_tag(
    either: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(either, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer, _ = bundle(either, key_a, d)
    sign_tag(either, key_a, d.pkg)
    home = _home(either, tmp_path, index_server)

    with store.request_log(home) as lines:
        _ok(_install(home, d))

    assert _listing_requests(lines, d), f"positive control: the log holds the listing: {lines}"
    assert not _tag_requests(lines, d, "sig"), lines
    blobs = home.ocx_home / "blobs"
    assert store.listed(blobs, d.leaf_digest) == {referrer}
    assert store.accepted(blobs, d.leaf_digest) == {referrer}
    registry_guard.deny(home)
    _ok(offline(home, d, "verify"))


def test_an_install_stores_the_one_listed_signer_and_reads_no_signature_after_it(
    either: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key, key_c: Key,
) -> None:
    three = _three(either, unique_repo, tmp_path, index_server, [key_a, key_b, key_c])
    home = _home(either, tmp_path, index_server)

    with store.request_log(home) as lines:
        _ok(_install(home, three.d))

    reads = [i for i, line in enumerate(lines) if f"/blobs/{three.blobs[0]}" in line]
    assert reads, f"positive control: the accepted signature was read: {lines}"
    later = [
        line for line in lines[reads[0]:]
        if any(f"/blobs/{blob}" in line for blob in three.blobs[1:])
    ]
    assert not later, later
    assert store.listed(home.ocx_home / "blobs", three.d.leaf_digest) == {three.referrer}


def test_a_changed_signer_list_refuses_offline_and_passes_when_the_registry_is_back(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key, key_c: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    three = _three(ocx, unique_repo, tmp_path, index_server, [key_a, key_b, key_c])
    d = three.d
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    assert store.listed(home.ocx_home / "blobs", d.leaf_digest) == {three.referrer}
    list_signers(ocx, index_server, home, d, three.other)
    registry_guard.deny(home)

    assert_refused(offline(home, d, "verify"), 77, "publisher_mismatch")

    registry_guard.allow(home)
    _ok(offline(home, d, "verify"))


def test_an_offline_sbom_with_nothing_stored_is_unreachable_and_never_an_empty_list(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    predicate = tmp_path / "sbom.cdx.json"
    predicate.write_bytes(PREDICATE)
    attest_key(ocx, key_a, d.pkg, predicate)
    referrer, _ = bundle(ocx, key_a, d)
    store.push_sbom_tag(ocx.registry, d.pkg.repo, d.leaf_digest, PREDICATE)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    assert store.listed(home.ocx_home / "blobs", d.leaf_digest) == {referrer}, "the signature only"
    registry_guard.deny(home)

    assert_refused(offline(home, d, "sbom"), 69, "registry_unavailable")


def test_a_refused_bundle_is_not_answered_by_a_listed_sig_tag(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    bundle(ocx, key_b, d)
    tag = sign_tag(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    assert_refused(_install(home, d), 77, "publisher_mismatch")

    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    assert store.tagged(export / "blobs", d.leaf_digest, "sig") == {tag}
    assert store.is_complete(export / "blobs", d.leaf_digest)
    consumer = _second_home(home, tmp_path, index_server, "importer")

    assert_refused(_import(consumer, export), 77, "publisher_mismatch")


def test_an_import_beside_the_accepted_signature_lists_every_entry_once(
    either: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key, key_c: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    """Three bundles, a `.sig` tag and a signed SBOM arrive; the accepted mark stays on the listed bundle."""
    three = _three(either, unique_repo, tmp_path, index_server, [key_a, key_b, key_c])
    d = three.d
    predicate = tmp_path / "sbom.cdx.json"
    predicate.write_bytes(PREDICATE)
    before = _referrer_digests(either, d)
    attest_key(either, three.listed, d.pkg, predicate)
    (attestation,) = _referrer_digests(either, d) - before
    tag = sign_tag(either, three.other, d.pkg)
    export = tmp_path / "export"
    _ok(_export(either, export, d.logical))
    home = _home(either, tmp_path, index_server)
    _ok(_install(home, d))

    _ok(_import(home, export))

    blobs = home.ocx_home / "blobs"
    descriptors = [m["digest"] for m in store.read_list(blobs, d.leaf_digest)["manifests"]]
    assert sorted(descriptors) == sorted(three.referrers | {attestation, tag})
    assert store.accepted(blobs, d.leaf_digest) == {three.referrer}
    registry_guard.deny(home)
    _ok(offline(home, d, "verify"))
    _ok(offline(home, d, "sbom"))


@pytest.mark.parametrize("order", ["bundle-first", "tag-first"])
def test_two_partial_exports_import_to_the_same_list_in_either_order(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, order: str,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer, _ = bundle(ocx, key_a, d)
    first = tmp_path / "with-bundle"
    _ok(_export(ocx, first, d.logical))
    delete_manifest(ocx.registry, d.pkg.repo, referrer)
    tag = sign_tag(ocx, key_a, d.pkg)
    sbom = store.push_sbom_tag(ocx.registry, d.pkg.repo, d.leaf_digest, PREDICATE)
    second = tmp_path / "with-tags"
    _ok(_export(ocx, second, d.logical))
    assert store.listed(first / "blobs", d.leaf_digest) == {referrer}
    assert store.listed(second / "blobs", d.leaf_digest) == {tag, sbom}
    for export in (first, second):
        store.strip_complete(export / "blobs", d.leaf_digest)
    home = _home(ocx, tmp_path, index_server)
    registry_guard.deny(home)

    for export in (first, second) if order == "bundle-first" else (second, first):
        _ok(_import(home, export))

    # Which signature is `accepted` follows the first import, so the marks are left out of the comparison.
    blobs = home.ocx_home / "blobs"
    assert store.listed(blobs, d.leaf_digest) == {referrer, tag, sbom}
    assert store.tagged(blobs, d.leaf_digest, "sig") == {tag}
    assert store.tagged(blobs, d.leaf_digest, "sbom") == {sbom}


def test_an_entry_without_its_data_counts_as_absent(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer, blob = bundle(ocx, key_a, d)
    home = _home(ocx, tmp_path, index_server)
    _ok(_install(home, d))
    delete_manifest(ocx.registry, d.pkg.repo, referrer)
    tag = sign_tag(ocx, key_a, d.pkg)
    export = tmp_path / "export"
    _ok(_export(ocx, export, d.logical))
    assert store.listed(export / "blobs", d.leaf_digest) == {tag}
    blobs = home.ocx_home / "blobs"
    assert store.listed(blobs, d.leaf_digest) == {referrer}
    store.remove_data(blobs, blob)
    registry_guard.deny(home)

    _ok(offline(home, d, "verify", "--blob-dir", str(export / "blobs")))


def test_an_export_asks_for_the_tag_the_home_never_saw_and_offline_it_refuses(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = publish(ocx, unique_repo, tmp_path, index_server, [key_a.entry])
    referrer, _ = bundle(ocx, key_a, d)
    tag = sign_tag(ocx, key_a, d.pkg)
    home = _home(ocx, tmp_path, index_server)
    cached = ("--cache-dir", str(tmp_path / "cache"))
    _ok(_install(home, d, *cached))
    assert store.listed(home.ocx_home / "blobs", d.leaf_digest) == {referrer}

    export = tmp_path / "export"
    _ok(_export(home, export, d.logical))

    assert store.listed(export / "blobs", d.leaf_digest) == {referrer, tag}
    assert store.tagged(export / "blobs", d.leaf_digest, "sig") == {tag}
    assert store.accepted(export / "blobs", d.leaf_digest) == set()
    assert store.is_complete(export / "blobs", d.leaf_digest)

    refused = _export(home, tmp_path / "again", d.logical, flags=("--offline", *cached))
    assert refused.returncode == 81, refused.stdout + refused.stderr
    assert "--no-referrers" in refused.stdout + refused.stderr


# ──────────────────────────────────────────────────────────────────────────────
# One package per form: the same answer online, from an import and from an export
# ──────────────────────────────────────────────────────────────────────────────

#: form -> the command that must succeed online, so each row compares something real
FORMS = {
    "bundle": "verify",
    "signature-referrer": "verify",
    "sig-tag": "verify",
    "att-tag": "sbom",
    "sbom-tag": "sbom-unverified",
    "bundle-and-sig-tag": "verify",
    "sbom-referrer-and-sbom-tag": "sbom-unverified",
}


def _make_form(
    form: str, ocx: OcxRunner, d: Declared, key: Key, tmp_path: Path,
) -> None:
    predicate = tmp_path / "sbom.cdx.json"
    predicate.write_bytes(PREDICATE)
    if form in ("bundle", "bundle-and-sig-tag"):
        sign_key(ocx, key, d.pkg)
    if form in ("sig-tag", "bundle-and-sig-tag"):
        sign_tag(ocx, key, d.pkg)
    if form == "signature-referrer":
        _simplesigned(ocx, d, key)
    if form == "att-tag":
        result = ocx.run(
            "package", "attest", "--platform", current_platform(), "--signature-format", "simplesigning",
            "--key", str(key.private), "--predicate", str(predicate), "--type", "cyclonedx", d.pkg.short,
            check=False, env_overlay={"OCX_KEY_PASSWORD": KEY_PASSWORD},
        )
        assert result.returncode == 0, result.stderr
    if form == "sbom-referrer-and-sbom-tag":
        attest_key(ocx, key, d.pkg, predicate)
    if form in ("sbom-tag", "sbom-referrer-and-sbom-tag"):
        tagged = PREDICATE.replace(b"mixed", b"tagged")
        store.push_sbom_tag(ocx.registry, d.pkg.repo, d.leaf_digest, tagged)


def _answers(
    runner: OcxRunner, ref: str, key: Key, *flags: str,
) -> dict[str, tuple[int, list[tuple[str, ...]]]]:
    commands = {
        "verify": ("verify", "--key", str(key.public)),
        "sbom": ("sbom", "--key", str(key.public)),
        "sbom-unverified": ("sbom", "--no-verify"),
    }
    answers = {}
    for name, (command, *args) in commands.items():
        result = _go(runner, *flags, "package", command, *args, "-p", current_platform(), ref)
        rows: list[tuple[str, ...]] = []
        if result.returncode == 0:
            report = json.loads(result.stdout)
            key_name = "signatures" if command == "verify" else "attestations"
            fields = ("signature_format", "discovery_method", "predicate_type", "verified", "digest", "referrer_digest")
            rows = sorted(tuple(str(row.get(f)) for f in fields) for row in report[key_name])
            assert rows, report
        answers[name] = (result.returncode, rows)
    return answers


@pytest.mark.parametrize("form", list(FORMS))
def test_every_form_answers_the_same_online_from_an_import_and_from_an_export(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, form: str,
) -> None:
    """The registry is cut off wherever the online answer was a signature for `verify` or an SBOM for `sbom`.

    Elsewhere it stays: what is stored cannot say that the registry holds nothing else, so without it the command ends 69.
    """
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    leaf = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    _make_form(form, ocx, Declared(pkg, None, "", leaf), key_a, tmp_path)  # type: ignore[arg-type]
    ref = f"{ocx.registry}/{pkg.short}"
    online = _answers(ocx, ref, key_a)
    assert online[FORMS[form]][0] == 0, online
    export = tmp_path / "export"
    _ok(_export(ocx, export, ref))
    importer = _home(ocx, tmp_path, index_server)
    _ok(_import(importer, export))
    attached = _second_home(importer, tmp_path, index_server, "attached")

    places = [
        (importer, ("--offline",)),
        (attached, ("--offline", "--index", str(export / "index"), "--blob-dir", str(export / "blobs"))),
    ]
    for runner, flags in places:
        for name, expected in online.items():
            if expected[0] == 0 and (name == "verify" or any("cyclonedx" in str(row) for row in expected[1])):
                registry_guard.deny(runner)
            else:
                registry_guard.allow(runner)
            assert _answers(runner, ref, key_a, *flags)[name] == expected, f"{name} {flags}"
