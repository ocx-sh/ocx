# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for signed `patch.v2` rule sets: push --sign, admission under a covering policy, refusals.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` (7.11.2 to 7.11.5, 7.12.3, 9.7, 12,
15.7). The config-layer rows of 15.7 live in
``test_config_v2_signing.py``.

Written ahead of the implementation: every assertion follows the ADR, never what a binary
happens to print. Each "both"-mode case runs twice, with a key pair and with the local
Sigstore stack (``sigstore`` compose profile), through the ``mode`` fixture.
"""

from __future__ import annotations

import json
import subprocess
from dataclasses import dataclass, field
from pathlib import Path

import pytest

from src import chains, documents
from src.documents import condition, rule, rule_set
from src.helpers import make_package
from src.index_signing import (
    KEY_PASSWORD,
    Key,
    keyless_entry,
    make_key,
    stack_table,
    toml_inline,
)
from src.registry import fetch_manifest_digest, list_referrers
from src.runner import OcxRunner, PackageInfo

pytestmark = pytest.mark.command("patch_push", "patch_sync", "patch_why")


# ---------------------------------------------------------------------------
# Signing modes
# ---------------------------------------------------------------------------


@dataclass
class Mode:
    """How one signing mode signs and what a host-local `[[trust.policy]]` names for it."""

    name: str
    flags: list[str]
    env: dict[str, str]
    signer: dict
    wrong_signer: dict
    config: str = ""
    wrong_issuer: dict | None = None
    extra: dict = field(default_factory=dict)


@pytest.fixture(params=["key", "keyless"])
def mode(request: pytest.FixtureRequest, tmp_path: Path) -> Mode:
    return _build_mode(request, request.param, tmp_path)


@pytest.fixture()
def key_mode(request: pytest.FixtureRequest, tmp_path: Path) -> Mode:
    return _build_mode(request, "key", tmp_path)


@pytest.fixture()
def keyless_mode(request: pytest.FixtureRequest, tmp_path: Path) -> Mode:
    return _build_mode(request, "keyless", tmp_path)


def _build_mode(request: pytest.FixtureRequest, name: str, tmp_path: Path) -> Mode:
    if name == "key":
        signing: Key = make_key(tmp_path / "key_a")
        other: Key = make_key(tmp_path / "key_b")
        return Mode(
            name,
            ["--sign", "--key", str(signing.private)],
            {"OCX_KEY_PASSWORD": KEY_PASSWORD},
            {"kind": "key", "key": str(signing.public)},
            {"kind": "key", "key": str(other.public)},
        )
    stack = request.getfixturevalue("sigstore_stack")
    token = request.getfixturevalue("identity_token")
    return Mode(
        name,
        [
            "--sign",
            "--fulcio-url",
            stack.fulcio_url,
            "--rekor-url",
            stack.rekor_url,
            "--identity-token-file",
            str(token),
        ],
        {},
        keyless_entry(stack),
        keyless_entry(stack, identity="someone-else@example.com"),
        config=stack_table(stack),
        wrong_issuer={
            **keyless_entry(stack),
            "oidc_issuer": "https://other-issuer.example",
        },
    )


# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


class Rig:
    """A base package, a rule-set repository and the host config that names it and its signer policy."""

    def __init__(self, ocx: OcxRunner, prefix: str, rules, tmp_path: Path) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.rules = rules
        self.tmp = tmp_path

    def companion(self, name: str = "a") -> str:
        repo = f"{self.prefix}_c_{name}"
        make_package(
            self.ocx,
            repo,
            "1.0.0",
            self.tmp,
            bins=[],
            env=[
                {
                    "key": f"CMP_{name.upper()}",
                    "type": "constant",
                    "value": "on",
                    "visibility": "public",
                }
            ],
            cascade=False,
            platform="any",
        )
        return f"{self.ocx.registry}/{repo}:1.0.0"

    def base(self) -> PackageInfo:
        pkg = make_package(
            self.ocx, f"{self.prefix}_b", "17.0.9", self.tmp, cascade=False
        )
        self.ocx.plain("package", "install", pkg.short)
        return pkg

    def rules_toml(self, companion: str, name: str = "r") -> str:
        return rule_set(
            rule(name, [companion], [condition("package:identifier", "glob", "*")])
        )

    def host(
        self,
        mode: Mode | None = None,
        *,
        source: str | None = None,
        signer: dict | None = None,
        scope: str | None = None,
        required: bool = False,
        registry: str | None = None,
    ) -> None:
        """Write the `$OCX_HOME` tier: the rule source, an optional covering policy, an optional `required`."""
        registry = registry or self.ocx.registry
        body = chains.toml_sources([source or self.rules.ref()])
        if mode is not None:
            body += mode.config
        if signer is not None:
            scope = scope or f"{registry}/{self.rules.repo}"
            body += f'\n[[trust.policy]]\nscope = "{scope}"\nsigners = [{toml_inline(signer)}]\n'
        if required:
            body += f'\n[registries."{registry}"]\nsignatures = "required"\n'
        chains.write_home_config(self.ocx, body)

    def push(
        self,
        toml: str,
        tag: str = "1.0.0",
        mode: Mode | None = None,
        *,
        ref: str | None = None,
        check: bool = True,
    ):
        return documents.push_rule_set(
            self.ocx,
            ref or self.rules.ref(tag),
            toml,
            self.rules.directory,
            sign=mode.flags if mode else None,
            check=check,
            env_overlay=mode.env if mode else None,
        )

    def sync(self, *, check: bool = True) -> subprocess.CompletedProcess[str]:
        return self.ocx.run("patch", "sync", check=check)

    def env_of(self, base: PackageInfo) -> dict[str, str]:
        result = self.ocx.run("package", "env", base.short)
        return {e["key"]: e["value"] for e in json.loads(result.stdout)["items"]}

    def pins(self) -> dict[str, bytes]:
        """Every rule-set pin file of the rules repository, by path."""
        root = self.ocx.ocx_home / "state" / "patch-rule-sets" / "pins"
        return {
            p.as_posix(): p.read_bytes()
            for p in root.rglob("*.json")
            if self.rules.repo in p.as_posix()
        }


@pytest.fixture()
def rig(ocx: OcxRunner, unique_repo: str, rule_set_repo, tmp_path: Path) -> Rig:
    return Rig(ocx, unique_repo, rule_set_repo, tmp_path)


def error_of(result: subprocess.CompletedProcess[str]) -> dict:
    return json.loads(result.stdout)["error"]


def failed_detail(result: subprocess.CompletedProcess[str]) -> str:
    """The `detail` slug of the one failed rule-set row of a `patch sync` report."""
    rows = [
        r for r in json.loads(result.stdout)["rule_sets"] if r["status"] == "failed"
    ]
    assert len(rows) == 1, result.stdout
    return rows[0]["detail"]


def entry_of(report: dict, rig: Rig) -> dict:
    rows = [r for r in report["rule_sets"] if rig.rules.repo in r["source"]]
    assert len(rows) == 1, report["rule_sets"]
    return rows[0]


def accepted_unsigned(rig: Rig) -> str:
    """Push and sync an unsigned rule set with no policy; returns its companion's reference."""
    companion = rig.companion()
    rig.push(rig.rules_toml(companion))
    rig.host()
    assert rig.sync().returncode == 0
    assert rig.pins(), "setup: the unsigned rule set was admitted"
    return companion


# ---------------------------------------------------------------------------
# patch push --sign, and admission under a covering policy (ADR 7.11.1, 7.11.5, 7.12.3)
# ---------------------------------------------------------------------------


def test_patch_push_sign_writes_a_signature_referrer(rig: Rig, mode: Mode) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=mode)

    digest = fetch_manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")
    status, index = list_referrers(rig.ocx.registry, rig.rules.repo, digest)
    assert status == 200 and index is not None
    assert index["manifests"], "the signature is a referrer of the rule-set manifest"


def test_patch_push_sign_failure_writes_no_tag(rig: Rig, key_mode: Mode) -> None:
    broken = Mode(
        **{**key_mode.__dict__, "env": {"OCX_KEY_PASSWORD": "not-the-password"}}
    )

    result = rig.push(rig.rules_toml(rig.companion()), mode=broken, check=False)

    assert result.returncode != 0
    with pytest.raises(RuntimeError):
        fetch_manifest_digest(rig.ocx.registry, rig.rules.repo, "1.0.0")


def test_signed_covered_rule_set_loads(rig: Rig, mode: Mode) -> None:
    companion = rig.companion()
    base = rig.base()
    rig.push(rig.rules_toml(companion), mode=mode)
    rig.host(mode, signer=mode.signer)

    report = json.loads(rig.sync().stdout)

    row = entry_of(report, rig)
    assert row["status"] == "pinned"
    assert row["signer_identities"], "a covering policy that passed is recorded"
    pin = json.loads(next(iter(rig.pins().values())))
    assert pin["verified_by"] == row["signer_identities"]
    assert "CMP_A" in rig.env_of(base)
    why = rig.ocx.json("patch", "why", base.short)
    assert why["rule_sets"][0]["signer_identities"] == row["signer_identities"]


def test_sync_verifies_an_unchanged_digest_again(rig: Rig, mode: Mode) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=mode)
    rig.host(mode, signer=mode.signer)
    assert rig.sync().returncode == 0

    second = json.loads(rig.sync().stdout)

    row = entry_of(second, rig)
    assert row["status"] == "unchanged"
    assert row["signer_identities"]


def test_unsigned_uncovered_loads_by_default_and_why_shows_unverified(rig: Rig) -> None:
    base = rig.base()
    companion = rig.companion()
    rig.push(rig.rules_toml(companion))
    rig.host()

    report = json.loads(rig.sync().stdout)

    row = entry_of(report, rig)
    assert row["status"] == "pinned"
    assert "signer_identities" not in row
    why = rig.ocx.json("patch", "why", base.short)
    assert "signer_identities" not in why["rule_sets"][0]
    assert "CMP_A" in rig.env_of(base)


# ---------------------------------------------------------------------------
# Refusals (ADR 7.11.3, 9.7): nothing is pinned, the previous pin stays
# ---------------------------------------------------------------------------


def test_tampered_rule_set_retagged_without_signature_refused(
    rig: Rig, mode: Mode
) -> None:
    companion = rig.companion()
    rig.push(rig.rules_toml(companion), mode=mode)
    rig.host(mode, signer=mode.signer)
    assert rig.sync().returncode == 0
    before = rig.pins()
    # Different bytes under the same tag, pushed raw: no signature refers to this digest.
    rig.rules.push_raw(rig.rules_toml(rig.companion("evil")))

    result = rig.sync(check=False)

    assert result.returncode == 81
    assert failed_detail(result) == "document_signature_required"
    assert rig.pins() == before, "a refused rule set keeps the previous pin"


def test_signature_for_old_digest_after_retag_refused(rig: Rig, key_mode: Mode) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=key_mode)
    rig.push(rig.rules_toml(rig.companion("b")))  # same tag, new digest, unsigned
    rig.host(key_mode, signer=key_mode.signer)

    result = rig.sync(check=False)

    assert result.returncode == 81
    assert failed_detail(result) == "document_signature_required"
    assert not rig.pins()


def test_wrong_signer_refused(rig: Rig, mode: Mode) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=mode)
    rig.host(mode, signer=mode.wrong_signer)

    result = rig.sync(check=False)

    assert result.returncode == 65
    assert failed_detail(result) == "signature_invalid"
    assert not rig.pins(), "a refused rule set is never pinned"


def test_wrong_issuer_refused(rig: Rig, keyless_mode: Mode) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=keyless_mode)
    rig.host(keyless_mode, signer=keyless_mode.wrong_issuer)

    result = rig.sync(check=False)

    assert result.returncode == 65
    assert failed_detail(result) == "signature_invalid"
    assert not rig.pins()


def test_refused_rule_set_keeps_previous_pin(rig: Rig, mode: Mode) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=mode)
    rig.host(mode, signer=mode.signer)
    assert rig.sync().returncode == 0
    before = rig.pins()
    rig.host(mode, signer=mode.wrong_signer)  # the policy now names someone else

    result = rig.sync(check=False)

    assert result.returncode == 65
    assert rig.pins() == before


def test_unsigned_refused_under_signatures_required_without_policy(rig: Rig) -> None:
    rig.push(rig.rules_toml(rig.companion()))
    rig.host(required=True)

    result = rig.sync(check=False)

    assert result.returncode == 81
    assert failed_detail(result) == "document_signature_required"
    assert not rig.pins()


def test_unsigned_refused_under_signatures_required_with_policy(
    rig: Rig, key_mode: Mode
) -> None:
    rig.push(rig.rules_toml(rig.companion()))
    rig.host(key_mode, signer=key_mode.signer, required=True)

    result = rig.sync(check=False)

    assert result.returncode == 81
    assert failed_detail(result) == "document_signature_required"
    assert not rig.pins()


def test_signed_rule_set_admitted_under_signatures_required(
    rig: Rig, key_mode: Mode
) -> None:
    rig.push(rig.rules_toml(rig.companion()), mode=key_mode)
    rig.host(key_mode, signer=key_mode.signer, required=True)

    report = json.loads(rig.sync().stdout)

    assert entry_of(report, rig)["signer_identities"]


# ---------------------------------------------------------------------------
# A policy edit takes effect at the next sync; accepted state is only dropped explicitly (ADR 7.11.5)
# ---------------------------------------------------------------------------


def test_host_policy_tightened_takes_effect_at_next_sync(
    rig: Rig, key_mode: Mode
) -> None:
    base = rig.base()
    accepted_unsigned(rig)
    before = rig.pins()
    rig.host(
        key_mode, signer=key_mode.signer
    )  # a covering policy the unsigned rule set cannot satisfy

    assert "CMP_A" in rig.env_of(base), (
        "a compose does not re-judge an accepted rule set"
    )
    result = rig.sync(check=False)

    assert result.returncode == 81
    assert rig.pins() == before, "the refused sync keeps the pin"
    assert "CMP_A" in rig.env_of(base)


def test_signatures_required_after_acceptance_stops_use_until_sync(
    rig: Rig, key_mode: Mode
) -> None:
    base = rig.base()
    companion = accepted_unsigned(rig)
    rig.host(key_mode, signer=key_mode.signer, required=True)

    # The pin has no recorded pass, so it does not count: offline, the compose fails closed.
    offline = rig.ocx.run("--offline", "package", "env", base.short, check=False)
    assert offline.returncode == 78
    assert error_of(offline)["detail"] == "patch_source_unsynced"

    # The unsigned rule set is refused at the sync (81, DP-19), never accepted again.
    assert rig.sync(check=False).returncode == 81

    # After signing, a sync restores it. Its companion is already unpacked, so it is not checked again.
    rig.push(rig.rules_toml(companion), mode=key_mode)
    restored = rig.sync(check=False)
    assert restored.returncode == 0, restored.stderr

    # A companion the sync has to unpack must itself be admitted on a required registry.
    rig.push(rig.rules_toml(rig.companion("b")), mode=key_mode)
    result = rig.sync(check=False)
    assert result.returncode == 81, (
        "the unsigned companion is refused at the sync (DP-19)"
    )


def test_deleting_a_pin_file_drops_the_accepted_rule_set(
    rig: Rig, key_mode: Mode
) -> None:
    base = rig.base()
    rig.push(rig.rules_toml(rig.companion()), mode=key_mode)
    rig.host(key_mode, signer=key_mode.signer)
    assert rig.sync().returncode == 0
    for path in rig.pins():
        Path(path).unlink()

    offline = rig.ocx.run("--offline", "package", "env", base.short, check=False)

    assert offline.returncode == 78
    assert error_of(offline)["detail"] == "patch_source_unsynced"


# ---------------------------------------------------------------------------
# A rule source on a second registry (the rule-set-only variant; the base-and-source case is A-UPG's)
# ---------------------------------------------------------------------------


def test_signed_rule_source_on_a_second_registry_resolves(
    rig: Rig, mode: Mode, mirror_registry: str
) -> None:
    rig.ocx.env["OCX_INSECURE_REGISTRIES"] = f"{rig.ocx.registry},{mirror_registry}"
    base = rig.base()
    companion = rig.companion()
    ref = f"{mirror_registry}/{rig.rules.repo}:1.0.0"
    rig.push(rig.rules_toml(companion), mode=mode, ref=ref)
    rig.host(
        mode,
        source=ref,
        signer=mode.signer,
        scope=f"{mirror_registry}/{rig.rules.repo}",
        registry=mirror_registry,
    )

    report = json.loads(rig.sync().stdout)

    row = next(r for r in report["rule_sets"] if r["source"] == ref)
    assert row["status"] == "pinned"
    assert row["signer_identities"]
    assert "CMP_A" in rig.env_of(base)


# ---------------------------------------------------------------------------
# Delegated policy, missing trust root, companions (ADR 7.11.2, 7.11.4, 7.11.5)
# ---------------------------------------------------------------------------


def test_root_declared_policy_verifies_rule_set(rig: Rig, key_mode: Mode) -> None:
    """The seed is an anchor: a policy it declares for a rule set it names makes that rule set verified."""
    base = rig.base()
    rig.push(rig.rules_toml(rig.companion()), mode=key_mode)
    pem = Path(key_mode.signer["key"]).read_text(encoding="utf-8")
    scope = f"{rig.ocx.registry}/{rig.rules.repo}"
    root = (
        f'[patches]\nsources = ["{rig.rules.ref()}"]\n\n'
        f'[[trust.policy]]\nscope = "{scope}"\n'
        f"signers = [{toml_inline({'kind': 'key', 'key_pem': pem})}]\n"
    )
    seed = f"{rig.ocx.registry}/{rig.prefix}_root:1.0.0"
    documents.push_config_v2(rig.ocx, seed, root, rig.tmp / "root")
    chains.seed_managed(rig.ocx, seed)
    chains.write_home_config(
        rig.ocx, ""
    )  # no host-local policy: only the root supplies one

    report = rig.ocx.json("config", "update")

    row = entry_of(report, rig)
    assert row["status"] == "pinned"
    assert row["signer_identities"], "the anchor's delegated policy verified the rule set"
    assert "CMP_A" in rig.env_of(base)


def test_keyless_policy_naming_an_instance_without_a_table_refused_as_invalid(
    rig: Rig, keyless_mode: Mode
) -> None:
    """A signature exists but the policy's instance has no local table, so it matches nobody: 65, not 81."""
    rig.push(rig.rules_toml(rig.companion()), mode=keyless_mode)
    bare = Mode(
        **{**keyless_mode.__dict__, "config": ""}
    )  # no [sigstore."<authority>"] table
    rig.host(bare, signer=keyless_mode.signer, required=True)

    result = rig.sync(check=False)

    assert result.returncode == 65
    assert failed_detail(result) == "signature_invalid"
    assert not rig.pins(), "an unverifiable rule set is never pinned"


def test_companion_without_index_entry_on_required_registry_refused(
    rig: Rig, key_mode: Mode
) -> None:
    """The rule set verifies, but its companion is a package: `required` with no publishers is refused at the sync (7.11.4, DP-19)."""
    base = rig.base()
    companion = rig.companion()
    rig.push(rig.rules_toml(companion), mode=key_mode)
    rig.host(key_mode, signer=key_mode.signer, required=True)

    result = rig.sync(check=False)

    assert result.returncode == 81
    assert error_of(result)["detail"] == "publishers_required"
    assert "CMP_A" not in rig.ocx.run("package", "env", base.short, check=False).stdout
