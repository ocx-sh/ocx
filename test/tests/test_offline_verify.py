# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
# ruff: noqa: F811  (a fixture imported for registration is named again as a test parameter)
"""Acceptance tests for offline / air-gapped ``ocx package verify`` (#196).

Contract source: ``.claude/artifacts/adr_offline_verify_trust_cache.md``.

For verify, ``OCX_OFFLINE`` scopes to the Sigstore trust services (the Rekor
public-key fetch and TUF) — NOT the artifact registry, which verify still reads
the signature referrer + bundle from (a local mirror, in air-gapped setups) once
the home and the blob directories have not satisfied the request. So offline verify:

- reuses cached or supplied trust material (which must carry a **pinned** Rekor
  key) and contacts no Sigstore service;
- fails with an actionable exit-78 error when no such material exists — it never
  silently skips verification.

Each test proves "no Sigstore-services network" by killing the Rekor endpoint
*after* the trust material is cached/supplied: a verify that still succeeds
cannot have fetched the Rekor key. The real Rekor cannot be stopped, so the
endpoint under test is either a :class:`TcpRelay` in front of it (where the
cache key must survive the kill) or a port nothing listens on.
"""
from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path
from urllib.parse import urlsplit

import pytest

from src import referrer_storage
from src import registry_guard as registry_guard_mod
from src.helpers import make_package
from src.index_signing import assert_retired_table_refused
from src.runner import OcxRunner, PackageInfo, current_platform
from tests.fixtures import adversarial, attestations
from tests.fixtures.sigstore_stack import SigstoreStack
from tests.fixtures.tcp_relay import TcpRelay
from tests.test_publisher_trust import (  # noqa: F401  (the fixtures register by import)
    Key,
    attest_key,
    index_server,
    install,
    key_a,
    key_b,
    publish,
    sign_key,
)


def _sign(ocx: OcxRunner, stack: SigstoreStack, token: Path, pkg: PackageInfo) -> None:
    """Sign ``pkg`` online against the real stack; publishes the signature referrer."""
    result = subprocess.run(
        [str(ocx.binary), "package", "sign", *stack.sign_args(token), pkg.short],
        capture_output=True,
        text=True,
        env=ocx.env, check=False,
    )
    assert result.returncode == 0, f"sign setup failed: {result.stderr}"


def _verify(
    ocx: OcxRunner,
    stack: SigstoreStack,
    pkg: PackageInfo,
    *,
    rekor_url: str | None = None,
    identity: str | None = None,
    extra_env: dict[str, str],
    json_format: bool = False,
) -> subprocess.CompletedProcess[str]:
    """Run ``package verify``. The trust root comes from ``extra_env`` only.

    No ``--sigstore-trusted-root`` flag: every test here is about what the *environment*
    supplies, which is what an air-gapped deployment actually configures.
    """
    return subprocess.run(
        [
            str(ocx.binary),
            *(["--format", "json"] if json_format else []),
            "package", "verify",
            "--certificate-identity", identity or stack.identity,
            "--certificate-oidc-issuer", stack.issuer,
            "--rekor-url", rekor_url or stack.rekor_url,
            "--platform", current_platform(),
            pkg.short,
        ],
        capture_output=True,
        text=True,
        env={**ocx.env, **extra_env}, check=False,
    )


def _rekor_relay(stack: SigstoreStack) -> TcpRelay:
    """A killable stand-in for Rekor at a fixed authority."""
    endpoint = urlsplit(stack.rekor_url)
    assert endpoint.hostname and endpoint.port, f"unexpected Rekor URL: {stack.rekor_url}"
    return TcpRelay(endpoint.hostname, endpoint.port)


# ──────────────────────────────────────────────────────────────────────────────
# Online verify populates the trust-root cache; a later OFFLINE verify reuses it
# ──────────────────────────────────────────────────────────────────────────────


def test_online_verify_populates_cache_then_offline_verify_succeeds(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
    tmp_path: Path,
) -> None:
    """Online verify caches trust material; OFFLINE verify reuses it, no Rekor fetch.

    Step 2 (online verify) TOFU-fetches the Rekor key and caches it with the
    Fulcio CA under ``$OCX_HOME/state/trust_root/``. The relay is then closed.
    Step 4 (``OCX_OFFLINE=1``, no ``OCX_SIGSTORE_TRUSTED_ROOT``) must succeed purely
    from the cache — if it fetched the Rekor key it would be refused and exit 81.
    Both runs address the same relay, so the cache entry is the same one.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)

    rekor = _rekor_relay(sigstore_stack)
    # Carries the CA and the CT log key but no Rekor key, so the online run must
    # fetch one. (A bare CA PEM would also lack the CT key, and without it the
    # certificate's SCT cannot be checked at all — refused before Rekor.)
    online = _verify(
        ocx, sigstore_stack, pkg,
        rekor_url=rekor.url,
        extra_env={"OCX_SIGSTORE_TRUSTED_ROOT": str(sigstore_stack.trusted_root_without_rekor_key(tmp_path))},
    )
    assert online.returncode == 0, f"online verify (cache populate) failed: {online.stderr}"

    rekor.close()

    offline = _verify(ocx, sigstore_stack, pkg, rekor_url=rekor.url, extra_env={"OCX_OFFLINE": "1"})
    assert offline.returncode == 0, (
        f"offline verify from cache must succeed with no Rekor fetch, got "
        f"{offline.returncode}\nstderr: {offline.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# OFFLINE verify from a WARM cache still ENFORCES identity — never silently skips
# ──────────────────────────────────────────────────────────────────────────────


def test_offline_verify_from_warm_cache_still_enforces_identity(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
    tmp_path: Path,
) -> None:
    """Warm the trust cache online, then OFFLINE verify with a WRONG identity → 77.

    The failure mode this guards against is offline verify degrading into a
    silent no-op (exit 0) once it cannot reach Sigstore. We prove it still runs
    the full crypto + identity check: after an online verify warms the cache and
    the Rekor relay is closed, an OFFLINE verify against a *different*
    ``--certificate-identity`` must fail with ``IdentityMismatch`` (exit 77) —
    the bundle verifies cryptographically from the cache, but the signer is not
    the expected one. Exit 0 here would mean verification was skipped.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)

    rekor = _rekor_relay(sigstore_stack)
    online = _verify(
        ocx, sigstore_stack, pkg,
        rekor_url=rekor.url,
        extra_env={"OCX_SIGSTORE_TRUSTED_ROOT": str(sigstore_stack.trusted_root_without_rekor_key(tmp_path))},
    )
    assert online.returncode == 0, f"online verify (cache populate) failed: {online.stderr}"

    # Kill Rekor: a pass can now only come from the cache.
    rekor.close()

    offline = _verify(
        ocx, sigstore_stack, pkg,
        rekor_url=rekor.url,
        identity="someone-else@example.com",
        extra_env={"OCX_OFFLINE": "1"},
    )
    assert offline.returncode == 77, (
        f"offline verify from a warm cache must still enforce identity (exit 77 on a "
        f"wrong signer), not silently skip — got {offline.returncode}\n"
        f"stderr: {offline.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# OFFLINE + no cached/supplied trust root → actionable fail, never skip
# ──────────────────────────────────────────────────────────────────────────────


def test_offline_verify_without_trust_material_fails_not_skips(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
) -> None:
    """OFFLINE verify with no cache and no override → exit 81 ``offline_mode``, naming the remedy.

    The package is signed (so a signature exists), but no prior verify ran, so
    the trust-root cache is empty. Rekor is deliberately left *reachable* here:
    the refusal must come from the offline policy, not from connectivity. It is
    a policy refusal (81), not a trust-root fault (78): online the same run
    would fetch the material.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)

    result = _verify(ocx, sigstore_stack, pkg, extra_env={"OCX_OFFLINE": "1"}, json_format=True)
    assert result.returncode == 81, (
        f"offline verify without trust material must fail with exit 81 (never skip), "
        f"got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    assert json.loads(result.stdout)["error"]["detail"] == "offline_mode", result.stdout
    assert "--sigstore-trusted-root" in result.stderr or "online verify" in result.stdout, (
        f"error must name the remedy, got: {result.stderr.strip()} {result.stdout.strip()}"
    )


def test_offline_verify_with_a_trusted_root_lacking_a_rekor_key_exits_81(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
    tmp_path: Path,
) -> None:
    """A well-formed trusted root with no Rekor key, OFFLINE → exit 81 ``offline_mode``, not 78 ``trust_root_load``.

    The document is valid; only the key fetch that `--offline` forbids is missing. The control runs the
    identical document online (Rekor reachable), where the key is fetched and the verify succeeds.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    keyless = {"OCX_SIGSTORE_TRUSTED_ROOT": str(sigstore_stack.trusted_root_without_rekor_key(tmp_path))}

    offline = _verify(ocx, sigstore_stack, pkg, extra_env={**keyless, "OCX_OFFLINE": "1"}, json_format=True)
    assert offline.returncode == 81, f"got {offline.returncode}\nstdout: {offline.stdout}\nstderr: {offline.stderr}"
    assert json.loads(offline.stdout)["error"]["detail"] == "offline_mode", offline.stdout

    online = _verify(ocx, sigstore_stack, pkg, extra_env=keyless)
    assert online.returncode == 0, f"the same document must verify online: {online.stderr}"


# ──────────────────────────────────────────────────────────────────────────────
# OCX_SIGSTORE_TRUSTED_ROOT override pins the Rekor key — no fetch (online)
# ──────────────────────────────────────────────────────────────────────────────


def test_trusted_root_override_pins_rekor_key_no_fetch(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
) -> None:
    """A trusted-root JSON supplies the Rekor key, so verify never fetches it.

    Verify addresses a dead Rekor port. With ``OCX_SIGSTORE_TRUSTED_ROOT`` pointing
    at a local trusted-root JSON (Fulcio CA + pinned Rekor key), it must still
    succeed — proving the key came from the file, not the endpoint, and that no
    TUF network fetch is required.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)

    result = _verify(
        ocx, sigstore_stack, pkg,
        rekor_url=adversarial.unreachable_rekor_url(),
        extra_env={"OCX_SIGSTORE_TRUSTED_ROOT": str(sigstore_stack.trusted_root_json)},
    )
    assert result.returncode == 0, (
        f"verify with OCX_SIGSTORE_TRUSTED_ROOT must succeed without a Rekor fetch, got "
        f"{result.returncode}\nstderr: {result.stderr.strip()}"
    )


def test_trusted_root_flag_and_env_take_the_file_url_spelling(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
) -> None:
    """D3 — both hand-reached doors read a bare path or a ``file://`` one.

    The config tier's ``[sigstore."<authority>"] trusted_root`` and these two flags read
    one grammar (`ocx-sh/ocx#379`), so the door an operator is most likely to use
    must not be the one covered by unit tests alone.

    Verify addresses a dead Rekor port throughout, so a pass can only come from
    the pinned key inside the trusted root the value names — and the bare-path
    leg is the control that shows the spelling, not the rung, is what the
    ``file://`` legs prove.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)

    root = sigstore_stack.trusted_root_json.resolve()

    def _verify_with_flag(value: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                str(ocx.binary),
                "package", "verify",
                "--certificate-identity", sigstore_stack.identity,
                "--certificate-oidc-issuer", sigstore_stack.issuer,
                "--rekor-url", adversarial.unreachable_rekor_url(),
                "--sigstore-trusted-root", value,
                "--platform", current_platform(),
                pkg.short,
            ],
            capture_output=True, text=True, env=ocx.env, check=False,
        )

    control = _verify_with_flag(str(root))
    assert control.returncode == 0, (
        f"the bare path form is the control and must verify, got "
        f"{control.returncode}\nstderr: {control.stderr.strip()}"
    )

    flag = _verify_with_flag(f"file://{root.as_posix()}")
    assert flag.returncode == 0, (
        f"--sigstore-trusted-root must read the file:// spelling, got "
        f"{flag.returncode}\nstderr: {flag.stderr.strip()}"
    )

    env = _verify(
        ocx, sigstore_stack, pkg,
        rekor_url=adversarial.unreachable_rekor_url(),
        extra_env={"OCX_SIGSTORE_TRUSTED_ROOT": f"file://{root.as_posix()}"},
    )
    assert env.returncode == 0, (
        f"OCX_SIGSTORE_TRUSTED_ROOT must read the file:// spelling, got "
        f"{env.returncode}\nstderr: {env.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# Fully air-gapped: OCX_OFFLINE + OCX_SIGSTORE_TRUSTED_ROOT, no Sigstore network
# ──────────────────────────────────────────────────────────────────────────────


def test_trusted_root_offline_air_gapped_verify(
    ocx: OcxRunner,
    published_package: PackageInfo,
    sigstore_stack: SigstoreStack,
    identity_token: Path,
) -> None:
    """OCX_OFFLINE + OCX_SIGSTORE_TRUSTED_ROOT verifies with zero Sigstore network.

    Install first (populates the local index so the tag resolves offline), sign,
    then verify against a dead Rekor port with ``OCX_OFFLINE=1`` + a trusted-root
    JSON. The pinned Rekor key means the SET verifies with no fetch.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    ocx.json("package", "install", "--select", pkg.short)  # populate local index

    result = _verify(
        ocx, sigstore_stack, pkg,
        rekor_url=adversarial.unreachable_rekor_url(),
        extra_env={"OCX_OFFLINE": "1", "OCX_SIGSTORE_TRUSTED_ROOT": str(sigstore_stack.trusted_root_json)},
    )
    assert result.returncode == 0, (
        f"air-gapped verify (OCX_OFFLINE + TUF root) must succeed, got "
        f"{result.returncode}\nstderr: {result.stderr.strip()}"
    )


def test_the_retired_trust_sigstore_spelling_is_refused_by_verify(ocx: OcxRunner) -> None:
    assert_retired_table_refused(ocx)


# ──────────────────────────────────────────────────────────────────────────────
# Publishers committed in the local index apply with no source built
# ──────────────────────────────────────────────────────────────────────────────

_HELLO_MARKER = "marker-"


def _committed_declared_package(ocx: OcxRunner, unique_repo: str, tmp_path: Path, server, key: Key, signer: Key):
    """A package whose root lists `key`, signed by `signer`, with the root committed by an install."""
    d = publish(ocx, unique_repo, tmp_path, server, [key.entry])
    sign_key(ocx, signer, d.pkg)
    return d


def test_offline_verify_reads_the_committed_publishers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_a)
    installed = install(ocx, d.logical)
    assert installed.returncode == 0, f"setup: the install must commit the root: {installed.stderr}"
    online_list = ocx.plain("index", "list", d.logical)
    online_catalog = ocx.plain("index", "catalog")

    verify = ("package", "verify", "-p", current_platform(), d.logical)
    via_env = ocx.plain(*verify, check=False, env_overlay={"OCX_OFFLINE": "1"})
    assert via_env.returncode == 0, via_env.stderr
    via_flag = ocx.plain("--offline", *verify, check=False)
    assert via_flag.returncode == 0, via_flag.stderr

    offline = {"OCX_OFFLINE": "1"}
    assert ocx.plain("index", "list", d.logical, env_overlay=offline).stdout == online_list.stdout
    assert ocx.plain("index", "catalog", env_overlay=offline).stdout == online_catalog.stdout


def test_a_registry_outside_the_index_namespaces_still_needs_an_identity(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_a)

    result = ocx.plain(
        "package", "verify", "-p", current_platform(), d.pkg.short, check=False, env_overlay={"OCX_OFFLINE": "1"},
    )
    assert result.returncode == 64, result.stderr


def _exec_hello_offline(ocx: OcxRunner, ref: str) -> subprocess.CompletedProcess[str]:
    return ocx.plain(
        "package", "exec", "-p", current_platform(), ref, "--", "hello", check=False, env_overlay={"OCX_OFFLINE": "1"},
    )


def test_offline_exec_runs_content_installed_without_a_check(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    """`--no-verify` skipped the check when the package was unpacked; a run never makes up for it."""
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    installed = install(ocx, d.logical, flags=("--no-verify",))
    assert installed.returncode == 0, installed.stderr

    result = _exec_hello_offline(ocx, d.logical)
    assert result.returncode == 0, result.stderr
    assert _HELLO_MARKER in result.stdout


def _env_no_pull_in_project(
    ocx: OcxRunner, tmp_path: Path, d, *, flags: tuple[str, ...],
) -> subprocess.CompletedProcess[str]:
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(f'[tools]\nhello = "{d.logical}"\n')

    def run(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(ocx.binary), *args], cwd=project, capture_output=True, text=True,
            env=ocx.env, stdin=subprocess.DEVNULL, check=False,
        )

    locked = run("lock", "--no-pull")
    assert locked.returncode == 0, locked.stderr
    installed = install(ocx, d.logical, flags=flags)
    assert installed.returncode == 0, installed.stderr
    return run("env", "--no-pull")


@pytest.mark.parametrize("flags", [(), ("--no-verify",)], ids=["checked", "no-verify"])
def test_env_no_pull_composes_installed_declared_content(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, flags: tuple[str, ...],
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_a)

    result = _env_no_pull_in_project(ocx, tmp_path, d, flags=flags)
    assert result.returncode == 0, result.stderr
    assert "not installed" not in result.stderr, result.stderr
    assert "links/default/hello" in result.stdout.replace("\\", "/"), result.stdout


# ──────────────────────────────────────────────────────────────────────────────
# Offline, a blob directory is read before the registry
# ──────────────────────────────────────────────────────────────────────────────


_PREDICATE = b'{"bomFormat":"CycloneDX","specVersion":"1.6","components":[{"type":"library","name":"honest-lib"}]}'


def _attested_export(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key: Key, *, tamper: bool = False,
) -> tuple[str, Path, OcxRunner]:
    """A signed and attested package, exported; returns its name, the export and a fresh consumer."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path, index=False)
    predicate = tmp_path / "sbom.cdx.json"
    predicate.write_bytes(_PREDICATE)
    attest_key(ocx, key, pkg, predicate)
    if tamper:
        # Before signing, while the attestation is the only referrer.
        subject, size = adversarial.subject_of(ocx.registry, pkg.repo, pkg.tag, platform=current_platform())
        attestations.tamper_attestation_payload(
            ocx.registry, pkg.repo, subject, size, replace=(b"honest-lib", b"evil-lib24"),
        )
    sign_key(ocx, key, pkg)
    export = tmp_path / "export"
    exported = ocx.plain("package", "export", "-o", str(export), pkg.short, check=False)
    assert exported.returncode == 0, exported.stdout + exported.stderr

    home = tmp_path / "consumer"
    home.mkdir()
    return pkg.short, export, OcxRunner(ocx.binary, home, ocx.registry)


def _read(
    consumer: OcxRunner, export: Path, verb: str, logical: str, *flags: str, blob_dirs: tuple[Path, ...] = (),
) -> subprocess.CompletedProcess[str]:
    """`ocx --offline package <verb>` against an export used in place."""
    dirs = [arg for root in blob_dirs or (export / "blobs",) for arg in ("--blob-dir", str(root))]
    return consumer.run(
        "--offline", "--index", str(export / "index"), *dirs,
        "package", verb, "-p", current_platform(), *flags, logical, check=False,
    )


def _broken_bundles(export: Path, target: Path) -> Path:
    """A copy of the export's blobs whose bundles no longer hash to their names."""
    shutil.copytree(export / "blobs", target)
    broken = 0
    for blob in target.rglob("data"):
        if b'"verificationMaterial"' in blob.read_bytes():
            blob.chmod(0o644)
            blob.write_bytes(b"not the bundle")
            broken += 1
    assert broken, "setup: the export carries no bundle"
    return target


def test_offline_sbom_and_verify_read_a_blob_directory_first(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    signer = ("--key", str(key_a.public))
    logical, export, consumer = _attested_export(ocx, unique_repo, tmp_path, key_a)
    registry_guard.deny(consumer)

    verified = _read(consumer, export, "verify", logical, *signer)
    assert verified.returncode == 0, verified.stdout + verified.stderr

    listed = _read(consumer, export, "sbom", logical, *signer)
    assert listed.returncode == 0, listed.stdout + listed.stderr
    report = json.loads(listed.stdout)
    assert report["verification"] == "verified"
    assert [entry["verified"] for entry in report["attestations"]] == [True]
    assert "local copy" in listed.stderr

    extracted = _read(consumer, export, "sbom", logical, *signer, "--output", "-")
    assert extracted.returncode == 0, extracted.stderr
    assert extracted.stdout.encode() == _PREDICATE
    assert "local copy" in extracted.stderr

    unchecked = _read(consumer, export, "sbom", logical, "--no-verify")
    assert unchecked.returncode == 0, unchecked.stdout + unchecked.stderr
    assert json.loads(unchecked.stdout)["verification"] == "unverified"
    assert "local copy" in unchecked.stderr
    assert registry_guard.count == 0, registry_guard.requests


@pytest.mark.parametrize("verb", ["verify", "sbom"])
def test_offline_a_broken_local_copy_does_not_end_the_search(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, verb: str,
) -> None:
    signer = ("--key", str(key_a.public))
    logical, export, consumer = _attested_export(ocx, unique_repo, tmp_path, key_a)
    broken = _broken_bundles(export, tmp_path / "broken")

    from_registry = _read(consumer, export, verb, logical, *signer, blob_dirs=(broken,))
    assert from_registry.returncode == 0, from_registry.stdout + from_registry.stderr
    assert "local copy" not in from_registry.stderr

    registry_guard.deny(consumer)
    next_dir = _read(consumer, export, verb, logical, *signer, blob_dirs=(broken, export / "blobs"))
    assert next_dir.returncode == 0, next_dir.stdout + next_dir.stderr
    assert registry_guard.count == 0, registry_guard.requests

    nowhere = _read(consumer, export, verb, logical, *signer, blob_dirs=(broken,))
    assert nowhere.returncode == 65, nowhere.stdout + nowhere.stderr
    assert json.loads(nowhere.stdout)["error"]["detail"] == "digest_mismatch"
    assert registry_guard.count > 0, "the registry is the last place to look"


@pytest.mark.parametrize("verb", ["verify", "sbom"])
def test_offline_an_unlistable_referrer_directory_does_not_end_the_search(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, verb: str,
) -> None:
    signer = ("--key", str(key_a.public))
    logical, export, consumer = _attested_export(ocx, unique_repo, tmp_path, key_a)
    unlistable = tmp_path / "unlistable"
    shutil.copytree(export / "blobs", unlistable)
    registry_guard.deny(consumer)
    lists = referrer_storage.list_files(unlistable)
    assert lists, "setup: the export carries no referrer lists"

    # A directory where the list belongs cannot be read on any platform, for root too.
    for path in lists:
        path.parent.chmod(0o755)
        path.unlink()
        path.mkdir()
    result = _read(consumer, export, verb, logical, *signer, blob_dirs=(unlistable, export / "blobs"))
    assert result.returncode == 0, result.stdout + result.stderr
    assert str(unlistable) in result.stderr
    assert registry_guard.count == 0, registry_guard.requests


def test_offline_sbom_reports_a_broken_local_signature_as_a_remote_one(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard,
) -> None:
    logical, export, consumer = _attested_export(ocx, unique_repo, tmp_path, key_a, tamper=True)
    registry_guard.deny(consumer)

    result = _read(consumer, export, "sbom", logical, "--key", str(key_a.public))
    assert result.returncode == 65, result.stdout + result.stderr
    assert json.loads(result.stdout)["error"]["detail"] == "signature_invalid"
    assert "local copy" not in result.stderr


def _signature_only_export(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key: Key,
) -> tuple[PackageInfo, Path, OcxRunner]:
    """Exported after signing and before attesting: the SBOM is in the registry only."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path, index=False)
    sign_key(ocx, key, pkg)
    export = tmp_path / "export"
    exported = ocx.plain("package", "export", "-o", str(export), pkg.short, check=False)
    assert exported.returncode == 0, exported.stdout + exported.stderr
    predicate = tmp_path / "sbom.cdx.json"
    predicate.write_bytes(_PREDICATE)
    attest_key(ocx, key, pkg, predicate)
    home = tmp_path / "consumer"
    home.mkdir()
    return pkg, export, OcxRunner(ocx.binary, home, ocx.registry)


@pytest.mark.parametrize("flags", [("--no-verify",), ()], ids=["no-verify", "no-flag"])
def test_offline_sbom_does_not_take_a_local_signature_for_an_sbom(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key,
    registry_guard: registry_guard_mod.RegistryGuard, flags: tuple[str, ...],
) -> None:
    pkg, export, consumer = _signature_only_export(ocx, unique_repo, tmp_path, key_a)

    listed = _read(consumer, export, "sbom", pkg.short, *flags)
    assert listed.returncode == 0, listed.stdout + listed.stderr
    types = [entry["predicate_type"] for entry in json.loads(listed.stdout)["attestations"]]
    assert "https://cyclonedx.org/bom" in types, types
    assert "local copy" not in listed.stderr

    extracted = _read(consumer, export, "sbom", pkg.short, *flags, "--type", "cyclonedx", "--output", "-")
    assert extracted.stdout.encode() == _PREDICATE, extracted.stderr

    registry_guard.deny(consumer)
    down = _read(consumer, export, "sbom", pkg.short, *flags)
    assert down.returncode == 69, down.stdout + down.stderr
    assert json.loads(down.stdout)["error"]["detail"] == "registry_unavailable"
    assert "local copy" not in down.stderr


def test_offline_sbom_output_skips_a_local_signature(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key,
) -> None:
    pkg, export, consumer = _signature_only_export(ocx, unique_repo, tmp_path, key_a)

    # The registry holds the signature too, so the newest of two types is ambiguous there, as online.
    online = consumer.run(
        "package", "sbom", "-p", current_platform(), "--no-verify", "--output", "-", pkg.short, check=False,
    )
    extracted = _read(consumer, export, "sbom", pkg.short, "--no-verify", "--output", "-")

    assert (extracted.returncode, extracted.stdout) == (online.returncode, online.stdout), extracted.stderr
    assert "local copy" not in extracted.stderr


@pytest.mark.parametrize("trusted", [True, False], ids=["signer", "another-key"])
def test_offline_sbom_checks_a_local_sbom_against_the_operator_policy(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_a: Key, key_b: Key,
    registry_guard: registry_guard_mod.RegistryGuard, trusted: bool,
) -> None:
    logical, export, consumer = _attested_export(ocx, unique_repo, tmp_path, key_a)
    scope = f"{ocx.registry}/{logical.rsplit(':', 1)[0]}"
    key = key_a if trusted else key_b
    (consumer.ocx_home / "config.toml").write_text(
        f'[[trust.policy]]\nscope = "{scope}"\nsigners = [{{ kind = "key", key = "{key.public.as_posix()}" }}]\n'
    )
    registry_guard.deny(consumer)

    result = _read(consumer, export, "sbom", logical)

    if trusted:
        assert result.returncode == 0, result.stdout + result.stderr
        report = json.loads(result.stdout)
        assert report["verification"] == "verified"
        assert any(entry["predicate_type"] == "https://cyclonedx.org/bom" for entry in report["attestations"])
        assert "local copy" in result.stderr
        assert registry_guard.count == 0, registry_guard.requests
    else:
        assert result.returncode == 65, result.stdout + result.stderr
        assert json.loads(result.stdout)["error"]["detail"] == "signature_invalid"
