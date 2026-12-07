# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
# ruff: noqa: F811  (a fixture imported for registration is named again as a test parameter)
"""Acceptance tests for offline / air-gapped ``ocx package verify`` (#196).

Contract source: ``.claude/artifacts/adr_offline_verify_trust_cache.md``.

For verify, ``OCX_OFFLINE`` scopes to the Sigstore trust services (the Rekor
public-key fetch and TUF) — NOT the artifact registry, which verify still reads
the signature referrer + bundle from (a local mirror, in air-gapped setups). So
offline verify:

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
import subprocess
from pathlib import Path
from urllib.parse import urlsplit

from src.index_signing import assert_retired_table_refused
from src.runner import OcxRunner, PackageInfo, current_platform
from tests.fixtures import adversarial
from tests.fixtures.sigstore_stack import SigstoreStack
from tests.fixtures.tcp_relay import TcpRelay
from tests.test_publisher_trust import (  # noqa: F401  (the fixtures register by import)
    Key,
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


def test_offline_exec_refuses_content_installed_unverified_with_an_unlisted_signer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key, key_b: Key,
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_b)
    installed = install(ocx, d.logical, flags=("--no-verify",))
    assert installed.returncode == 0, installed.stderr

    result = _exec_hello_offline(ocx, d.logical)
    assert result.returncode == 77, result.stderr
    assert _HELLO_MARKER not in result.stdout, "the tool must not run"


def test_offline_exec_verifies_content_signed_by_the_listed_signer(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_a)
    installed = install(ocx, d.logical, flags=("--no-verify",))
    assert installed.returncode == 0, installed.stderr

    result = _exec_hello_offline(ocx, d.logical)
    assert result.returncode == 0, result.stderr
    assert _HELLO_MARKER in result.stdout
    markers = [p for p in (ocx.ocx_home / "packages").rglob("*") if p.parent.name == "verified" and p.is_file()]
    assert markers, "a verified run leaves a verified marker"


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


def test_env_no_pull_does_not_count_unverified_declared_content_as_installed(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_a)

    result = _env_no_pull_in_project(ocx, tmp_path, d, flags=("--no-verify",))
    assert result.returncode == 0, result.stderr
    assert "hello not installed; run `ocx pull` to fetch or drop --no-pull" in result.stderr, result.stderr
    assert "links/default/hello" not in result.stdout.replace("\\", "/"), f"unverified content composed:\n{result.stdout}"


def test_env_no_pull_composes_verified_declared_content(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, index_server, key_a: Key,
) -> None:
    d = _committed_declared_package(ocx, unique_repo, tmp_path, index_server, key_a, key_a)

    result = _env_no_pull_in_project(ocx, tmp_path, d, flags=())
    assert result.returncode == 0, result.stderr
    assert "not installed" not in result.stderr, result.stderr
    assert "links/default/hello" in result.stdout.replace("\\", "/"), result.stdout
