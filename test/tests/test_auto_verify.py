# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for policy-gated auto-verify on install/pull (#99).

When an operator `[[trust.policy]]` (in `$OCX_HOME/config.toml`) covers a
package, `ocx package install` / `ocx package pull` verify its Sigstore
signature automatically at the metadata-first seam — after the manifest digest
resolves, before any layer download. A covered-but-invalid signature aborts the
install fail-closed (no package-store or symlink state). No policy → no verify
(trust is opt-in). `--no-verify` / `OCX_NO_VERIFY` opt out with a single WARN
(the flag wins over the env).

Auto-verify has no flag tier. A policy signer names its Sigstore instance with
`sigstore = "<authority>"`, and the instance table `[sigstore."<authority>"]`
carries the local stack's trust root (Fulcio CA and pinned Rekor key). That is
what makes the tests hermetic AND what makes them falsifiable: the SET was
signed by the local Rekor, so a verify that reached the public instance instead
would fail against a root that never signed it. `OCX_SIGSTORE_TRUSTED_ROOT` is read by
`package verify` and `package sbom` only, so this path ignores it and it is not used here.

Identity and issuer come from the stack fixture rather than literals — the local
dex mints exactly one identity, and restating it here would be a second source
of truth for it. Sign and install target the host platform so the signed
platform digest is the one auto-verify resolves.
"""
from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

from src.helpers import rglob_no_links
from src.index_signing import (
    assert_retired_table_refused,
    authority,
    private_authority,
    stack_table,
)
from src.runner import OcxRunner, PackageInfo, current_platform
from src.toolchain_fixtures import remove_package_tree
from tests.fixtures.sigstore_stack import SigstoreStack
from tests.test_attest import attest, cyclonedx_predicate

#: Any identity the local dex cannot mint. Its counterpart — the one that DOES
#: pass — is `sigstore_stack.identity`, never a literal.
BAD_IDENTITY = "someone-else@example.com"


def _policy_scope(ocx: OcxRunner, pkg: PackageInfo) -> str:
    """The canonical `registry/repository` the auto-verify gate matches on."""
    return f"{ocx.registry}/{pkg.repo}"


def _write_operator_policy(
    ocx: OcxRunner, scope: str, identity: str, issuer: str, *, trusted_root: str | None = None
) -> None:
    """Write a `[[trust.policy]]` into `$OCX_HOME/config.toml` (operator tier)."""
    config = ocx.ocx_home / "config.toml"
    config.write_text(
        f'[[trust.policy]]\nscope = "{scope}"\n'
        f'signers = [{{ kind = "keyless", identity = "{identity}", oidc_issuer = "{issuer}", '
        f'sigstore = "{private_authority()}" }}]\n' + stack_table(trusted_root=trusted_root)
    )


def _sign(ocx: OcxRunner, stack: SigstoreStack, token: Path, pkg: PackageInfo) -> None:
    """Sign `pkg` online against the real stack; publishes the signature referrer."""
    result = subprocess.run(
        [str(ocx.binary), "package", "sign", *stack.sign_args(token), pkg.short],
        capture_output=True, text=True, env=ocx.env, check=False,
    )
    assert result.returncode == 0, f"sign setup failed: {result.stderr}"


def _run(ocx: OcxRunner, verb: str, *packages: str, flags: tuple[str, ...] = (), extra_env: dict[str, str] | None = None) -> subprocess.CompletedProcess:
    """Run `ocx package <verb> -p <host platform> [flags] <packages...>`."""
    return subprocess.run(
        [str(ocx.binary), "package", verb, "-p", current_platform(), *flags, *packages],
        capture_output=True, text=True, env={**ocx.env, **(extra_env or {})}, check=False,
    )


def _assert_no_partial_state(ocx: OcxRunner, pkg: PackageInfo) -> None:
    """A fail-closed abort must leave no assembled package and no candidate symlink."""
    packages_dir = ocx.ocx_home / "packages"
    assert not packages_dir.exists() or not list(rglob_no_links(packages_dir, "metadata.json")), (
        "fail-closed install must not assemble a package (aborts before download)"
    )
    which = _run(ocx, "which", pkg.short, flags=("--candidate",))
    assert which.returncode != 0, "fail-closed install must not create a candidate symlink"


def _tuf(stack: SigstoreStack) -> dict[str, str]:
    """Extra env for auto-verify: none. The private instance's root comes from the table
    `_write_operator_policy` writes, never from `OCX_SIGSTORE_TRUSTED_ROOT`."""
    return {}


# ──────────────────────────────────────────────────────────────────────────────
# Policy-covered + valid signature → install auto-verifies and succeeds
# ──────────────────────────────────────────────────────────────────────────────


def test_policy_covered_valid_signature_installs(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """A matching policy + valid signature → install verifies and exits 0."""
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)

    result = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert result.returncode == 0, (
        f"policy-covered valid signature must install, got {result.returncode}\nstderr: {result.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# Policy-covered + wrong identity → abort fail-closed before download (exit 77)
# ──────────────────────────────────────────────────────────────────────────────


def test_policy_covered_identity_mismatch_aborts_fail_closed(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """Signature valid but signer ≠ policy identity → exit 77, no partial state."""
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), BAD_IDENTITY, sigstore_stack.issuer)

    result = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert result.returncode == 77, (
        f"identity mismatch must abort with exit 77, got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    _assert_no_partial_state(ocx, pkg)


# ──────────────────────────────────────────────────────────────────────────────
# Policy-covered + no signature → abort fail-closed (exit 79)
# ──────────────────────────────────────────────────────────────────────────────


def test_policy_covered_unsigned_aborts_fail_closed(
    ocx: OcxRunner, published_package: PackageInfo, sigstore_stack: SigstoreStack,
) -> None:
    """A policy-covered package with no signature → exit 79, no partial state."""
    pkg = published_package  # never signed
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)

    result = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert result.returncode == 79, (
        f"unsigned policy-covered package must abort with exit 79, got {result.returncode}\n"
        f"stderr: {result.stderr.strip()}"
    )
    _assert_no_partial_state(ocx, pkg)


# ──────────────────────────────────────────────────────────────────────────────
# No policy → install proceeds without verification (opt-in trust)
# ──────────────────────────────────────────────────────────────────────────────


def test_no_policy_installs_without_verification(
    ocx: OcxRunner, published_package: PackageInfo,
) -> None:
    """No `[[trust.policy]]` at all → the (unsigned) package installs, exit 0."""
    pkg = published_package  # unsigned, and no config.toml written
    result = _run(ocx, "install", pkg.short)
    assert result.returncode == 0, (
        f"a package no policy covers must install without verification, got {result.returncode}\n"
        f"stderr: {result.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# --no-verify opts out with a single WARN across the batch
# ──────────────────────────────────────────────────────────────────────────────


def test_no_verify_skips_with_single_warn(
    ocx: OcxRunner, published_two_versions: tuple[PackageInfo, PackageInfo],
    sigstore_stack: SigstoreStack,
) -> None:
    """`--no-verify` skips two covered packages with exactly one WARN (once/invocation)."""
    v1, v2 = published_two_versions  # same repo → one scope covers both; neither signed
    _write_operator_policy(ocx, _policy_scope(ocx, v1), sigstore_stack.identity, sigstore_stack.issuer)

    result = _run(ocx, "install", v1.short, v2.short, flags=("--no-verify",))
    assert result.returncode == 0, (
        f"--no-verify must skip verification and install, got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    warns = result.stderr.lower().count("verification skipped")
    assert warns == 1, f"expected exactly one WARN per invocation, got {warns}\nstderr: {result.stderr.strip()}"


# ──────────────────────────────────────────────────────────────────────────────
# Flag wins over env: OCX_NO_VERIFY skips, --verify overrides it back on
# ──────────────────────────────────────────────────────────────────────────────


def test_verify_flag_overrides_env_opt_out(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """`OCX_NO_VERIFY=1` skips (exit 0); adding `--verify` forces verify → exit 77."""
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), BAD_IDENTITY, sigstore_stack.issuer)  # would fail if verified

    skipped = _run(ocx, "install", pkg.short, extra_env={"OCX_NO_VERIFY": "1"})
    assert skipped.returncode == 0, (
        f"OCX_NO_VERIFY=1 must skip verification, got {skipped.returncode}\nstderr: {skipped.stderr.strip()}"
    )

    held = _run(ocx, "install", pkg.short, flags=("--verify",), extra_env=_tuf(sigstore_stack))
    assert held.returncode == 0, f"unpacked content is not checked again\nstderr: {held.stderr.strip()}"

    # So the next install must unpack it.
    remove_package_tree(ocx.ocx_home / "packages")

    # Fresh env-only opt-out, but --verify on the command line wins over it.
    forced = _run(ocx, "install", pkg.short, flags=("--verify",), extra_env={"OCX_NO_VERIFY": "1", **_tuf(sigstore_stack)})
    assert forced.returncode == 77, (
        f"--verify must override OCX_NO_VERIFY and re-verify (exit 77 on the bad policy), "
        f"got {forced.returncode}\nstderr: {forced.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# `ocx package pull` is gated too
# ──────────────────────────────────────────────────────────────────────────────


def test_pull_is_policy_gated(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """`ocx package pull` aborts fail-closed on a covered-but-mismatched signature."""
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), BAD_IDENTITY, sigstore_stack.issuer)

    result = _run(ocx, "pull", pkg.short, extra_env=_tuf(sigstore_stack))
    assert result.returncode == 77, (
        f"pull must be policy-gated and abort with exit 77, got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    packages_dir = ocx.ocx_home / "packages"
    assert not packages_dir.exists() or not list(rglob_no_links(packages_dir, "metadata.json")), (
        "fail-closed pull must not materialise the package"
    )


# ──────────────────────────────────────────────────────────────────────────────
# Offline + pinned trust material → auto-verify works with no Sigstore network
# ──────────────────────────────────────────────────────────────────────────────


def test_offline_auto_verify_with_pinned_material(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """Online install caches content; an OFFLINE re-install verifies from the pinned
    Rekor key.

    Install carries no `--rekor-url`, so any key fetch would go to the DEFAULT
    public endpoint — which `OCX_OFFLINE=1` forbids, and whose key never signed
    this SET. A pass therefore proves the pinned key was used and no
    Sigstore-services request was made.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)

    online = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert online.returncode == 0, f"online install (cache warm) failed: {online.stderr.strip()}"

    offline = _run(ocx, "install", pkg.short, extra_env={"OCX_OFFLINE": "1", **_tuf(sigstore_stack)})
    assert offline.returncode == 0, (
        f"offline install with pinned material must auto-verify and succeed, got "
        f"{offline.returncode}\nstderr: {offline.stderr.strip()}"
    )


def test_offline_auto_verify_reads_the_file_url_spelling(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """D1 — auto-verify reads the table's ``trusted_root`` in the ``file://`` spelling too.

    ``ocx package verify`` and auto-verify read the root at two different
    call sites, so a widening applied to one and not the other leaves an
    operator holding "the root takes ``file://`` except on install".

    Offline is what makes it discriminating: with the spelling unconsumed there
    is no pinned Rekor key, install carries no ``--rekor-url``, and
    ``OCX_OFFLINE=1`` forbids the default-endpoint fetch — so the run fails
    closed rather than passing for some other reason.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    spelled_root = f"file://{sigstore_stack.trusted_root_json.resolve().as_posix()}"
    _write_operator_policy(
        ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer, trusted_root=spelled_root
    )
    spelled: dict[str, str] = {}

    online = _run(ocx, "install", pkg.short, extra_env=spelled)
    assert online.returncode == 0, f"online install (cache warm) failed: {online.stderr.strip()}"

    offline = _run(ocx, "install", pkg.short, extra_env={"OCX_OFFLINE": "1", **spelled})
    assert offline.returncode == 0, (
        f"auto-verify must read the file:// spelling of the table trusted_root, got "
        f"{offline.returncode}\nstderr: {offline.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# OCX_SIGSTORE_TRUSTED_ROOT is a `package verify` / `package sbom` input, not an install one
# ──────────────────────────────────────────────────────────────────────────────


def test_the_trusted_root_variable_does_not_supply_the_root_of_an_install_time_verify(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """The variable alone cannot satisfy auto-verify; the convention file can.

    1. Install under a policy naming the private instance, whose table carries no root, with the stack's
       root in `OCX_SIGSTORE_TRUSTED_ROOT` only: refused 78 `sigstore_trusted_root_missing`, exactly
       as with the variable unset.
    2. Positive control: `package verify` of the same package in the same environment passes, so the
       root itself is good and only the install path ignored it.
    3. The same root at the instance's convention path, variable unset: the install passes.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    name = authority(sigstore_stack)
    ocx.ocx_home.joinpath("config.toml").write_text(
        f'[[trust.policy]]\nscope = "{_policy_scope(ocx, pkg)}"\n'
        f'signers = [{{ kind = "keyless", identity = "{sigstore_stack.identity}", '
        f'oidc_issuer = "{sigstore_stack.issuer}", sigstore = "{name}" }}]\n'
        f'[sigstore."{name}"]\nfulcio_url = "{sigstore_stack.fulcio_url}"\n'
        f'rekor_url = "{sigstore_stack.rekor_url}"\n'
    )
    variable = {"OCX_SIGSTORE_TRUSTED_ROOT": str(sigstore_stack.trusted_root_json)}

    def install(env: dict[str, str]) -> subprocess.CompletedProcess[str]:
        return ocx.run("package", "install", "-p", current_platform(), pkg.short, check=False, env_overlay=env)

    without_root = install({})
    assert without_root.returncode == 78, without_root.stderr
    with_variable = install(variable)
    assert with_variable.returncode == without_root.returncode, with_variable.stderr
    for refused in (without_root, with_variable):
        assert json.loads(refused.stdout)["error"]["detail"] == "sigstore_trusted_root_missing", refused.stdout
    _assert_no_partial_state(ocx, pkg)

    control = subprocess.run(
        [
            str(ocx.binary), "package", "verify", "-p", current_platform(),
            "--sigstore", name, "--rekor-url", sigstore_stack.rekor_url,
            "--certificate-identity", sigstore_stack.identity,
            "--certificate-oidc-issuer", sigstore_stack.issuer, pkg.short,
        ],
        capture_output=True, text=True, env={**ocx.env, **variable}, check=False,
    )
    assert control.returncode == 0, f"the root must verify with the variable: {control.stderr.strip()}"

    convention = ocx.ocx_home / "sigstore" / "instances" / name.replace(":", "_") / "trusted-root.json"
    convention.parent.mkdir(parents=True)
    convention.write_bytes(sigstore_stack.trusted_root_json.read_bytes())
    installed = install({})
    assert installed.returncode == 0, installed.stderr.strip()


# ──────────────────────────────────────────────────────────────────────────────
# The bypass is closed: every auto-install surface is gated, not just install/pull
# ──────────────────────────────────────────────────────────────────────────────


def test_package_exec_is_policy_gated(
    ocx: OcxRunner, published_package: PackageInfo, sigstore_stack: SigstoreStack,
) -> None:
    """`ocx package exec` auto-installs — a policy-covered unsigned package must
    abort (exit 79), not silently install and run the binary (the closed bypass)."""
    pkg = published_package  # never signed
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)

    result = subprocess.run(
        [str(ocx.binary), "package", "exec", "-p", current_platform(), pkg.short, "--", "hello"],
        capture_output=True, text=True, env={**ocx.env, **_tuf(sigstore_stack)}, check=False,
    )
    assert result.returncode == 79, (
        f"exec on a policy-covered unsigned package must abort (79), not silently install, "
        f"got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    _assert_no_partial_state(ocx, pkg)


def test_package_env_is_policy_gated(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """`ocx package env` auto-installs — a covered-but-mismatched signature must
    abort (exit 77), not silently install (the closed bypass)."""
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), BAD_IDENTITY, sigstore_stack.issuer)

    result = subprocess.run(
        [str(ocx.binary), "package", "env", pkg.short],
        capture_output=True, text=True, env={**ocx.env, **_tuf(sigstore_stack)}, check=False,
    )
    assert result.returncode == 77, (
        f"env on a covered-but-mismatched package must abort (77), not silently install, "
        f"got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    _assert_no_partial_state(ocx, pkg)


# ──────────────────────────────────────────────────────────────────────────────
# Offline auto-verify still ENFORCES the policy — never silently skips
# ──────────────────────────────────────────────────────────────────────────────


def test_offline_auto_verify_bad_policy_still_enforced(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path,
) -> None:
    """An OFFLINE install that unpacks again under a BAD_IDENTITY policy must abort (exit 77).

    Complements ``test_offline_auto_verify_with_pinned_material`` (the GOOD-policy
    pass): here we warm the index+content online under a GOOD policy, flip the
    policy to a wrong identity, delete the unpacked package, then install OFFLINE
    from the layers the home still holds. The signature verifies
    cryptographically from the pinned key (no fetch — see that test), but the
    signer is not the policy identity, so auto-verify must fail (77). Exit 0
    would mean offline auto-verify silently skipped the identity check.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)

    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)
    online = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert online.returncode == 0, f"online install (index+content warm) failed: {online.stderr.strip()}"

    # Without this the package is still unpacked, and unpacked content is not checked again.
    remove_package_tree(ocx.ocx_home / "packages")

    # Flip the policy to a wrong signer: the crypto still passes from the pinned
    # key, so only the identity check can produce the failure below.
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), BAD_IDENTITY, sigstore_stack.issuer)

    offline = _run(ocx, "install", pkg.short, extra_env={"OCX_OFFLINE": "1", **_tuf(sigstore_stack)})
    assert offline.returncode == 77, (
        f"offline auto-verify under a bad policy must still enforce identity (exit 77), "
        f"not silently skip — got {offline.returncode}\nstderr: {offline.stderr.strip()}"
    )


# ──────────────────────────────────────────────────────────────────────────────
# `ocx exec` (toolchain-tier) is gated too — the 6th auto-verify surface
# ──────────────────────────────────────────────────────────────────────────────


def test_run_is_policy_gated(
    ocx: OcxRunner, published_package: PackageInfo, sigstore_stack: SigstoreStack, tmp_path,
) -> None:
    """`ocx exec` auto-installs the toolchain — a policy-covered unsigned tool must
    abort (exit 79), not silently install and run the binary.

    `ocx exec` is the toolchain-tier auto-install surface (the sixth, alongside
    install/pull/exec/env/`package env`). It resolves an `ocx.toml` binding to a
    package and installs on demand; the auto-verify gate must fire there too. We
    lock with `--no-pull` so the store stays empty and `run` is the surface that
    triggers the install + gate.
    """
    pkg = published_package  # never signed
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)

    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\n{pkg.repo} = "{ocx.registry}/{pkg.repo}:{pkg.tag}"\n'
    )

    tuf_env = _tuf(sigstore_stack)
    lock = subprocess.run(
        [str(ocx.binary), "lock", "--no-pull"],
        cwd=project, capture_output=True, text=True, env={**ocx.env, **tuf_env}, check=False,
    )
    assert lock.returncode == 0, f"lock setup failed: rc={lock.returncode}\nstderr: {lock.stderr.strip()}"

    result = subprocess.run(
        [str(ocx.binary), "exec", "--", "hello"],
        cwd=project, capture_output=True, text=True, env={**ocx.env, **tuf_env}, check=False,
    )
    assert result.returncode == 79, (
        f"ocx exec on a policy-covered unsigned tool must abort (79), not silently install "
        f"and run — got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    _assert_no_partial_state(ocx, pkg)


# ──────────────────────────────────────────────────────────────────────────────
# S-015 — attestations on the subject must not break or crowd install-time
# signature verification (`auto_verify.rs`'s `VerifyContentMode::Signature`)
# ──────────────────────────────────────────────────────────────────────────────

#: A minimal SLSA v1 provenance predicate, distinct from the cyclonedx SBOM
#: attached alongside it — two attestations of different predicate types on
#: one subject is closer to a real-world referrer set than one.
_PROVENANCE_PREDICATE = (
    '{"runDetails":{"builder":{"id":"https://ci.example/builder@v1"}}}'
)


def _attach_two_attestations(
    ocx: OcxRunner, stack: SigstoreStack, token: Path, pkg: PackageInfo, tmp_path: Path,
) -> None:
    """Attach a cyclonedx SBOM and a slsaprovenance1 attestation to `pkg`."""
    cdx = attest(ocx, stack, token, pkg, cyclonedx_predicate(tmp_path))
    assert cdx.returncode == 0, f"cyclonedx attest setup failed: {cdx.stderr}"

    provenance_path = tmp_path / "provenance.json"
    provenance_path.write_text(_PROVENANCE_PREDICATE)
    prov = attest(ocx, stack, token, pkg, provenance_path, predicate_type="slsaprovenance1")
    assert prov.returncode == 0, f"provenance attest setup failed: {prov.stderr}"


def test_policy_covered_valid_signature_with_attestations_installs(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path, tmp_path: Path,
) -> None:
    """A matching policy + valid signature installs even with attestations
    attached to the same subject (S-015): `auto_verify.rs` sets
    `VerifyContentMode::Signature`, so referrer discovery must not be
    confused by the attestation referrers sharing the manifest.

    Paired with the mismatch test below on the identical attested subject:
    together they are this suite's established positive-evidence-of-
    verification pattern (mirrors `test_policy_covered_valid_signature_installs`
    / `test_policy_covered_identity_mismatch_aborts_fail_closed` above) — a
    silently-skipped verify would make BOTH exit 0, so the pair is what
    proves verification actually ran rather than "attestations happened to
    not matter here".
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _attach_two_attestations(ocx, sigstore_stack, identity_token, pkg, tmp_path)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), sigstore_stack.identity, sigstore_stack.issuer)

    result = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert result.returncode == 0, (
        f"policy-covered valid signature on an attestation-carrying subject must "
        f"install, got {result.returncode}\nstderr: {result.stderr.strip()}"
    )


def test_policy_covered_identity_mismatch_with_attestations_aborts(
    ocx: OcxRunner, published_package: PackageInfo,
    sigstore_stack: SigstoreStack, identity_token: Path, tmp_path: Path,
) -> None:
    """Same attested subject, wrong policy identity -> still aborts fail-closed.

    The half of the S-015 pair proving verification did not silently pass:
    if attestations somehow crowded out signature verification, this would
    exit 0 instead of 77.
    """
    pkg = published_package
    _sign(ocx, sigstore_stack, identity_token, pkg)
    _attach_two_attestations(ocx, sigstore_stack, identity_token, pkg, tmp_path)
    _write_operator_policy(ocx, _policy_scope(ocx, pkg), BAD_IDENTITY, sigstore_stack.issuer)

    result = _run(ocx, "install", pkg.short, extra_env=_tuf(sigstore_stack))
    assert result.returncode == 77, (
        f"identity mismatch on an attestation-carrying subject must still abort "
        f"with exit 77, got {result.returncode}\nstderr: {result.stderr.strip()}"
    )
    _assert_no_partial_state(ocx, pkg)


# ──────────────────────────────────────────────────────────────────────────────
# A system-locked `signatures = "required"` cannot be opted out of
# ──────────────────────────────────────────────────────────────────────────────


def _require_signatures(ocx: OcxRunner, tmp_path: Path, *, locked: bool) -> Path:
    """`signatures = "required"` for the test registry, in the system tier (locked) or `$OCX_HOME` (not)."""
    toml = f'[registries."{ocx.registry}"]\nsignatures = "required"\n'
    if not locked:
        (ocx.ocx_home / "config.toml").write_text(toml)
        return ocx.ocx_home / "config.toml"
    system = tmp_path / "system-config.toml"
    system.write_text(toml)
    ocx.env["__OCX_TESTING_SYSTEM_CONFIG"] = str(system)
    return system


@pytest.mark.requires_testing_build
@pytest.mark.parametrize("via", ["flag", "env"])
def test_no_verify_is_refused_under_a_system_locked_required(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path, via: str,
) -> None:
    """`--no-verify` / `OCX_NO_VERIFY` under a system-locked `required` exits 81 `no_verify_refused`, names the
    system config file and installs nothing. The unlocked twin below is the control that the refusal is the lock's."""
    pkg = published_package
    system = _require_signatures(ocx, tmp_path, locked=True)

    flags = ("--no-verify",) if via == "flag" else ()
    extra_env = {"OCX_NO_VERIFY": "1"} if via == "env" else None
    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "package", "install", "-p", current_platform(), *flags, pkg.short],
        capture_output=True, text=True, env={**ocx.env, **(extra_env or {})}, check=False,
    )
    assert result.returncode == 81, f"got {result.returncode}\nstdout: {result.stdout}\nstderr: {result.stderr}"
    error = json.loads(result.stdout)["error"]
    assert error["detail"] == "no_verify_refused"
    assert str(system) in error["message"], error["message"]
    _assert_no_partial_state(ocx, pkg)


@pytest.mark.requires_testing_build
def test_no_verify_is_honoured_under_an_unlocked_required(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path,
) -> None:
    """The same `required` set in `$OCX_HOME` is not an operator lock: the opt-out warns once and installs."""
    pkg = published_package
    _require_signatures(ocx, tmp_path, locked=False)

    result = _run(ocx, "install", pkg.short, flags=("--no-verify",))
    assert result.returncode == 0, result.stderr
    assert result.stderr.lower().count("verification skipped") == 1, result.stderr


def test_the_retired_trust_sigstore_spelling_is_refused_by_install(ocx: OcxRunner) -> None:
    assert_retired_table_refused(ocx)
