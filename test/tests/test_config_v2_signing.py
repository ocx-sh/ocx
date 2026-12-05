# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for signed `config.v2` documents: push `--sign`, refresh verification, `verified_by`, trust classes.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` (7.2.3, 7.11, 9.7, 12, 15.7);
the rule-set rows live in ``test_patch_rule_sets_signing.py``. Every assertion follows the ADR.
A "both"-mode case runs with a cosign key pair and against the local Sigstore stack
(``sigstore`` compose profile); a "key" case runs with keys only.
Exit codes and slugs (ADR 9.7): a missing signature where a policy requires one is 81
``document_signature_required``; a present but invalid signature, or one from a signer the
policy does not allow, is 65 ``signature_invalid``. A refused refresh keeps the accepted state.
"""

from __future__ import annotations

import json
import tomllib
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import pytest

from src import chains, documents
from src.helpers import make_package
from src.index_signing import private_authority, stack_table
from src.registry import (
    fetch_manifest_digest,
    list_referrers,
    referrers_fallback_tag,
)
from src.runner import OcxRunner
from tests.fixtures import cosign

pytestmark = pytest.mark.command(
    "config_push", "config_update", "config_why", "config_upgrade"
)

_KEYS = Path(__file__).parent / "fixtures" / "golden" / "keys"
#: The committed golden pair (public material only matters here; its password is `ocxtest`).
KEY_A_PRIVATE = _KEYS / "cosign.key"
KEY_A_PUBLIC = _KEYS / "cosign.pub"
KEY_PASSWORD = "ocxtest"

BAD_IDENTITY = "not-the-signer@example.com"
BAD_ISSUER = "https://not-the-issuer.example"
VERIFIED_PHRASE_UNVERIFIED = "unverified"


# ---------------------------------------------------------------------------
# Signing modes
# ---------------------------------------------------------------------------


@dataclass
class Signing:
    """One signing mode: the push flags, the policy signer entry and the host tables that go with it."""

    mode: str  # "key" | "keyless"
    keys: dict[str, tuple[Path, str]] = field(
        default_factory=dict
    )  # name -> (private, public pem)
    stack: Any = None
    token: Path | None = None

    def flags(self, which: str = "a") -> list[str]:
        if self.mode == "key":
            return documents.sign_args(self.keys[which][0])
        return [
            "--sign",
            "--fulcio-url",
            self.stack.fulcio_url,
            "--rekor-url",
            self.stack.rekor_url,
            "--identity-token-file",
            str(self.token),
        ]

    @property
    def env(self) -> dict[str, str]:
        return {"OCX_KEY_PASSWORD": KEY_PASSWORD} if self.mode == "key" else {}

    @property
    def host_table(self) -> str:
        """The `[sigstore."<authority>"]` table a keyless verification needs; empty in key mode."""
        return stack_table(self.stack) if self.mode == "keyless" else ""

    def entry(
        self,
        which: str = "a",
        *,
        identity: str | None = None,
        issuer: str | None = None,
    ) -> dict[str, str]:
        """A `[[trust.policy]]` signer entry that accepts this mode's signer (or a deliberately wrong one)."""
        if self.mode == "key":
            return {"kind": "key", "key_pem": self.keys[which][1]}
        return {
            "kind": "keyless",
            "identity": identity or self.stack.identity,
            "oidc_issuer": issuer or self.stack.issuer,
            "sigstore": private_authority(),
        }


def _inline(entry: dict[str, str]) -> str:
    return "{ " + ", ".join(f"{k} = {json.dumps(v)}" for k, v in entry.items()) + " }"


def policy(scope: str, *entries: dict[str, str]) -> str:
    """One `[[trust.policy]]` block (inline key material only: it must travel in a document)."""
    return f'[[trust.policy]]\nscope = "{scope}"\nsigners = [{", ".join(_inline(e) for e in entries)}]\n'


def _generate_key(directory: Path) -> tuple[Path, str]:
    directory.mkdir(parents=True, exist_ok=True)
    try:
        result = cosign.run(
            directory, "generate-key-pair", env={"COSIGN_PASSWORD": KEY_PASSWORD}
        )
    except cosign.CosignUnavailable as unavailable:
        pytest.skip(f"the locked toolchain has no cosign for this host: {unavailable}")
    assert result.returncode == 0, f"cosign generate-key-pair failed: {result.stderr}"
    return directory / "cosign.key", (directory / "cosign.pub").read_text()


def _key_signing(tmp_path: Path) -> Signing:
    return Signing(
        "key",
        keys={
            "a": (KEY_A_PRIVATE, KEY_A_PUBLIC.read_text()),
            "b": _generate_key(tmp_path / "key_b"),
        },
    )


@pytest.fixture()
def key_signing(tmp_path: Path) -> Signing:
    return _key_signing(tmp_path)


@pytest.fixture(params=["key", "keyless"])
def signing(request: pytest.FixtureRequest, tmp_path: Path) -> Signing:
    """Both signing modes; the Sigstore stack comes up only for the keyless leg."""
    if request.param == "key":
        return _key_signing(tmp_path)
    return Signing(
        "keyless",
        stack=request.getfixturevalue("sigstore_stack"),
        token=request.getfixturevalue("identity_token"),
    )


# ---------------------------------------------------------------------------
# Documents, host config and report readers
# ---------------------------------------------------------------------------


class Docs:
    """Named config repositories under one unique prefix on one registry; push, retag, read."""

    def __init__(
        self,
        ocx: OcxRunner,
        prefix: str,
        tmp_path: Path,
        signing: Signing,
        registry: str | None = None,
    ) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.signing = signing
        self.registry = registry or ocx.registry
        self.dir = tmp_path / "push"
        self.dir.mkdir(exist_ok=True)

    def repo(self, name: str) -> str:
        return f"{self.prefix}_{name}"

    def scope(self, name: str) -> str:
        return f"{self.registry}/{self.repo(name)}"

    def ref(self, name: str, tag: str = "1.0.0") -> str:
        return f"{self.scope(name)}:{tag}"

    def push(
        self,
        name: str,
        toml: str = "",
        *,
        tag: str = "1.0.0",
        sign: str | None = None,
        check: bool = True,
    ):
        """Push a document; `sign` names the key (`"a"`, `"b"`) or `"keyless"`, `None` pushes unsigned."""
        flags = self.signing.flags(sign or "a") if sign else None
        return documents.push_config_v2(
            self.ocx,
            self.ref(name, tag),
            toml,
            self.dir,
            sign=flags,
            check=check,
            env_overlay=self.signing.env if sign else None,
        )

    def retag_raw(self, name: str, toml: str, *, tag: str = "1.0.0") -> str:
        """Move `tag` to a different, unsigned document by hand (a tampered or hijacked tag)."""
        return documents.push_raw_document(
            self.registry, self.repo(name), toml, tag=tag
        )

    def digest(self, name: str, tag: str = "1.0.0") -> str:
        return fetch_manifest_digest(self.registry, self.repo(name), tag)

    def everything(self) -> str:
        """A scope covering every document this prefix pushed."""
        return f"{self.registry}/{self.prefix}_*"


@pytest.fixture()
def docs(ocx: OcxRunner, unique_repo: str, tmp_path: Path, signing: Signing) -> Docs:
    return Docs(ocx, unique_repo, tmp_path, signing)


@pytest.fixture()
def kdocs(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, key_signing: Signing
) -> Docs:
    return Docs(ocx, unique_repo, tmp_path, key_signing)


def host(ocx: OcxRunner, signing: Signing, *parts: str) -> None:
    """Write the host-local tier (`$OCX_HOME/config.toml`): the given blocks plus the Sigstore table a keyless run needs."""
    chains.write_home_config(ocx, "".join(parts) + signing.host_table)


def required(registry: str) -> str:
    return f'[registries."{registry}"]\nsignatures = "required"\n'


def seed(ocx: OcxRunner, reference: str) -> None:
    chains.seed_managed(ocx, reference)


def update(ocx: OcxRunner):
    return ocx.run("config", "update", check=False)


def why(ocx: OcxRunner) -> dict:
    return ocx.json("config", "why")


def detail(result) -> str:
    return json.loads(result.stdout)["error"]["detail"]


def assert_refused(result, code: int, slug: str) -> None:
    assert result.returncode == code, (
        f"expected exit {code} `{slug}`, got {result.returncode}\nstdout: {result.stdout}\nstderr: {result.stderr}"
    )
    assert detail(result) == slug, f"expected detail `{slug}`, got {result.stdout}"


def layer_of(report: dict, docs: Docs, name: str) -> dict:
    wanted = docs.scope(name)
    for layer in report["config_layers"]:
        if layer["reference"].split("@")[0].rsplit(":", 1)[0] == wanted:
            return layer
    raise AssertionError(
        f"no layer for {wanted} in {[x['reference'] for x in report['config_layers']]}"
    )


def assert_verified(layer: dict) -> None:
    assert layer.get("verified_by"), (
        f"layer must carry verified_by (ADR 7.11.3): {layer}"
    )


def assert_unverified(layer: dict) -> None:
    assert not layer.get("verified_by"), f"layer must not carry verified_by: {layer}"


def accepted_digest(ocx: OcxRunner, docs: Docs, name: str) -> str:
    return layer_of(why(ocx), docs, name)["manifest_digest"]


def chain_dir(ocx: OcxRunner) -> Path:
    return ocx.ocx_home / "state" / "config-chain"


def extends(*refs: str) -> str:
    return f"extends = {json.dumps(list(refs))}\n"


# ---------------------------------------------------------------------------
# Push with --sign
# ---------------------------------------------------------------------------


def test_push_sign_attaches_a_signature_to_the_document_digest(
    docs: Docs, signing: Signing
) -> None:
    """The signature is a referrer of the document manifest digest (ADR 7.11.1)."""
    docs.push("org", "", sign="a")

    status, index = list_referrers(docs.registry, docs.repo("org"), docs.digest("org"))
    assert status == 200, "zot serves the Referrers API"
    assert index["manifests"], (
        "`config push --sign` must leave a signature referrer on the document digest"
    )


def test_push_sign_failure_writes_no_tag(kdocs: Docs) -> None:
    """Every tag is written after the signature: a push that fails to sign leaves the tag unset."""
    result = documents.push_config_v2(
        kdocs.ocx,
        kdocs.ref("org"),
        "",
        kdocs.dir,
        sign=documents.sign_args(Path("env://OCX_TEST_SIGNING_KEY_THAT_IS_NOT_SET")),
        check=False,
    )

    assert result.returncode != 0, "a signing failure must fail the push"
    assert detail(result) == "key_unreadable"
    with pytest.raises(RuntimeError):
        kdocs.digest("org")


# ---------------------------------------------------------------------------
# Accepting a covered, signed layer
# ---------------------------------------------------------------------------


def test_signed_covered_config_layer_loads(
    docs: Docs, signing: Signing, ocx: OcxRunner
) -> None:
    docs.push("org", "", sign="a")
    host(ocx, signing, policy(docs.scope("org"), signing.entry()))
    seed(ocx, docs.ref("org"))

    result = update(ocx)

    assert result.returncode == 0, result.stderr
    layer = layer_of(why(ocx), docs, "org")
    assert_verified(layer)
    if signing.mode == "keyless":
        assert signing.stack.identity in layer["verified_by"], (
            "keyless verified_by names the certificate identity"
        )
    # `verified_by` is the recorded pass (ADR 7.11.5): it persists in the pointer.
    pointer = tomllib.loads(
        (chain_dir(ocx) / "current.toml").read_text(encoding="utf-8")
    )
    assert pointer["config_layer"][0]["verified_by"]


def test_tampered_layer_retagged_without_signature_refused(
    docs: Docs, signing: Signing, ocx: OcxRunner
) -> None:
    docs.push("org", "", sign="a")
    host(ocx, signing, policy(docs.scope("org"), signing.entry()))
    seed(ocx, docs.ref("org"))
    assert update(ocx).returncode == 0
    accepted = accepted_digest(ocx, docs, "org")

    docs.retag_raw("org", '[registry]\ndefault = "evil.example"\n')
    refused = update(ocx)

    assert_refused(refused, 81, "document_signature_required")
    assert accepted_digest(ocx, docs, "org") == accepted, (
        "a refused refresh keeps the accepted chain"
    )


def test_wrong_signer_refused(docs: Docs, signing: Signing, ocx: OcxRunner) -> None:
    docs.push("org", "", sign="a")
    wrong = (
        signing.entry("b")
        if signing.mode == "key"
        else signing.entry(identity=BAD_IDENTITY)
    )
    host(ocx, signing, policy(docs.scope("org"), wrong))
    seed(ocx, docs.ref("org"))

    assert_refused(update(ocx), 65, "signature_invalid")
    assert not (chain_dir(ocx) / "current.toml").exists(), (
        "a refused first refresh accepts nothing"
    )


@pytest.fixture()
def keyless_signing(sigstore_stack: Any, identity_token: Path) -> Signing:
    return Signing("keyless", stack=sigstore_stack, token=identity_token)


def test_wrong_issuer_refused(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, keyless_signing: Signing
) -> None:
    docs = Docs(ocx, unique_repo, tmp_path, keyless_signing)
    docs.push("org", "", sign="a")
    host(
        ocx,
        keyless_signing,
        policy(docs.scope("org"), keyless_signing.entry(issuer=BAD_ISSUER)),
    )
    seed(ocx, docs.ref("org"))

    assert_refused(update(ocx), 65, "signature_invalid")


def test_keyless_private_instance_without_trusted_root_refused_on_required(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, keyless_signing: Signing
) -> None:
    """A private instance without a trusted root cannot check a keyless bundle; a required document is refused and nothing is accepted."""
    docs = Docs(ocx, unique_repo, tmp_path, keyless_signing)
    docs.push("org", "", sign="a")
    # The instance is known but names no `trusted_root`, and the cache is cold: the bundle cannot be checked.
    stack = keyless_signing.stack
    no_root = (
        f'[sigstore."{private_authority()}"]\n'
        f'fulcio_url = "{stack.fulcio_url}"\nrekor_url = "{stack.rekor_url}"\n'
    )
    chains.write_home_config(
        ocx,
        required(docs.registry)
        + policy(docs.scope("org"), keyless_signing.entry())
        + no_root,
    )
    seed(ocx, docs.ref("org"))

    # A private instance without a root is a configuration gap: 78, naming the key to set.
    # The offline cold-cache case (81 per DP-20) is unreachable here: `config update` is refused offline
    # (`offline_mode`) before any verification, and the public instance's cache needs the network to fill.
    assert_refused(update(ocx), 78, "sigstore_trusted_root_missing")
    assert why(ocx)["config_layers"] == [], "nothing was accepted"


def test_signature_for_old_digest_after_retag_refused(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    """The signature binds the digest: it follows neither a tag move nor a re-uploaded manifest."""
    kdocs.push("org", "", sign="a")
    old_digest = kdocs.digest("org")
    host(ocx, key_signing, policy(kdocs.scope("org"), key_signing.entry()))
    seed(ocx, kdocs.ref("org"))
    assert update(ocx).returncode == 0

    kdocs.retag_raw("org", '[registry]\ndefault = "other.example"\n')
    assert kdocs.digest("org") != old_digest
    assert_refused(update(ocx), 81, "document_signature_required")


# ---------------------------------------------------------------------------
# Unsigned documents and `signatures = "required"`
# ---------------------------------------------------------------------------


def test_unsigned_uncovered_loads_by_default_and_why_shows_unverified(
    docs: Docs, signing: Signing, ocx: OcxRunner
) -> None:
    docs.push("org", "")
    host(ocx, signing)  # no policy, no requirement
    seed(ocx, docs.ref("org"))

    assert update(ocx).returncode == 0, (
        "nothing is required by default (owner decision)"
    )
    assert_unverified(layer_of(why(ocx), docs, "org"))
    plain = ocx.plain("config", "why")
    assert VERIFIED_PHRASE_UNVERIFIED in (plain.stdout + plain.stderr).lower()


def test_unsigned_refused_under_signatures_required_without_policy(
    docs: Docs, signing: Signing, ocx: OcxRunner
) -> None:
    docs.push("org", "")
    host(ocx, signing, required(docs.registry))
    seed(ocx, docs.ref("org"))

    assert_refused(update(ocx), 81, "document_signature_required")


def test_unsigned_refused_under_signatures_required_with_policy(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("org", "")
    host(
        ocx,
        key_signing,
        required(kdocs.registry),
        policy(kdocs.scope("org"), key_signing.entry()),
    )
    seed(ocx, kdocs.ref("org"))

    assert_refused(update(ocx), 81, "document_signature_required")


# ---------------------------------------------------------------------------
# Delegation: a document supplies policy only for the names it lists, and never for itself
# ---------------------------------------------------------------------------


def test_document_policy_cannot_cover_itself(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    """The seed rule: a document never vouches for itself, even when it is signed by the key it names."""
    kdocs.push("org", policy(kdocs.scope("org"), key_signing.entry()), sign="a")
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("org"))

    assert update(ocx).returncode == 0
    assert_unverified(layer_of(why(ocx), kdocs, "org"))


def test_delegated_policy_adds_to_host_local_policy(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    """Host policy and a verified root's delegated policy both apply (AND): key a and key b must both have signed."""
    kdocs.push("base", "", sign="a")
    first = kdocs.digest("base")
    kdocs.push("base", "", sign="b")
    assert kdocs.digest("base") == first, (
        "the same document signed twice keeps one digest, two signatures"
    )
    kdocs.push(
        "root",
        extends(kdocs.ref("base"))
        + policy(kdocs.scope("base"), key_signing.entry("b")),
        sign="a",
    )
    host(
        ocx,
        key_signing,
        policy(kdocs.scope("root"), key_signing.entry("a")),
        policy(kdocs.scope("base"), key_signing.entry("a")),
    )
    seed(ocx, kdocs.ref("root"))

    assert update(ocx).returncode == 0
    report = why(ocx)
    assert_verified(layer_of(report, kdocs, "root"))
    assert len(layer_of(report, kdocs, "base")["verified_by"]) == 2, (
        "both applicable policies passed"
    )


def test_delegated_policy_wrong_signer_refused_though_host_policy_passes(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("base", "", sign="a")
    kdocs.push(
        "root",
        extends(kdocs.ref("base"))
        + policy(kdocs.scope("base"), key_signing.entry("b")),
        sign="a",
    )
    host(
        ocx,
        key_signing,
        policy(kdocs.scope("root"), key_signing.entry("a")),
        policy(kdocs.scope("base"), key_signing.entry("a")),
    )
    seed(ocx, kdocs.ref("root"))

    assert_refused(update(ocx), 65, "signature_invalid")


def test_unverified_base_policy_cannot_satisfy_required_for_named_document(
    ocx: OcxRunner,
    mirror_registry: str,
    unique_repo: str,
    tmp_path: Path,
    key_signing: Signing,
) -> None:
    """An unverified base U names V on a `required` registry with a policy for an attacker key; the attacker signs V.

    The unanchored policy never counts as coverage, so `required` still refuses V (ADR 7.11.3).
    """
    ocx.env["OCX_INSECURE_REGISTRIES"] = f"{ocx.registry},{mirror_registry}"
    zot = Docs(ocx, unique_repo, tmp_path, key_signing)
    far = Docs(ocx, unique_repo, tmp_path, key_signing, registry=mirror_registry)
    far.push("v", "", sign="b")  # the attacker's key
    zot.push(
        "u", extends(far.ref("v")) + policy(far.scope("v"), key_signing.entry("b"))
    )
    zot.push("root", extends(zot.ref("u")), sign="a")
    host(
        ocx,
        key_signing,
        required(mirror_registry),
        policy(zot.scope("root"), key_signing.entry("a")),
    )
    seed(ocx, zot.ref("root"))

    assert_refused(update(ocx), 81, "document_signature_required")


def test_delegated_policy_ignored_for_unnamed_repository(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    """A delegated policy applies only to documents its author names directly, and only when its scope matches."""
    kdocs.push("base", "")  # unsigned, and the policy below is not for it
    kdocs.push(
        "root",
        extends(kdocs.ref("base"))
        + policy(kdocs.scope("elsewhere"), key_signing.entry("b")),
        sign="a",
    )
    host(ocx, key_signing, policy(kdocs.scope("root"), key_signing.entry("a")))
    seed(ocx, kdocs.ref("root"))

    assert update(ocx).returncode == 0, "no applicable policy binds the unsigned base"
    report = why(ocx)
    assert_verified(layer_of(report, kdocs, "root"))
    assert_unverified(layer_of(report, kdocs, "base"))


def test_child_of_unverified_base_stays_unverified_under_its_policy(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    """The laundering case: unverified U names V with a policy for the attacker; the attacker signs V. V is never verified."""
    kdocs.push("v", "", sign="b")
    kdocs.push(
        "u", extends(kdocs.ref("v")) + policy(kdocs.scope("v"), key_signing.entry("b"))
    )
    kdocs.push("root", extends(kdocs.ref("u")), sign="a")
    host(ocx, key_signing, policy(kdocs.scope("root"), key_signing.entry("a")))
    seed(ocx, kdocs.ref("root"))

    assert update(ocx).returncode == 0, (
        "on `if_declared` an unanchored policy that passes accepts the base unverified"
    )
    report = why(ocx)
    assert_verified(layer_of(report, kdocs, "root"))
    assert_unverified(layer_of(report, kdocs, "u"))
    assert_unverified(layer_of(report, kdocs, "v"))


# ---------------------------------------------------------------------------
# Trust-class filter (ADR 7.2.3)
# ---------------------------------------------------------------------------

_PACKAGE_POLICY_SCOPE = "ghcr.io/acme/*"


def test_trust_class_filter_drops_package_policy_from_an_unverified_base(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    # The base also sets an ordinary key, so `why` has one to mark: the dropped policy is listed apart.
    kdocs.push(
        "u",
        policy(_PACKAGE_POLICY_SCOPE, key_signing.entry("b"))
        + '\n[registry]\ndefault = "u.example"\n',
    )
    kdocs.push("root", extends(kdocs.ref("u")), sign="a")
    host(ocx, key_signing, policy(kdocs.scope("root"), key_signing.entry("a")))
    seed(ocx, kdocs.ref("root"))

    assert update(ocx).returncode == 0
    report = why(ocx)
    # `scope` names the dropped config key, `from` the document that declared it.
    dropped = [d for d in report["dropped_policies"] if d["scope"] == "trust.policy"]
    assert len(dropped) == 1, (
        f"the unverified base's package policy must be dropped and marked: {report['dropped_policies']}"
    )
    assert dropped[0]["from"].startswith(kdocs.scope("u"))
    assert layer_of(report, kdocs, "u")["unverified_keys"], (
        "`why` marks the keys an unverified non-root layer set"
    )


def test_trust_class_filter_keeps_package_policy_from_a_verified_base(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("u", policy(_PACKAGE_POLICY_SCOPE, key_signing.entry("b")), sign="a")
    kdocs.push("root", extends(kdocs.ref("u")), sign="a")
    host(ocx, key_signing, policy(kdocs.everything(), key_signing.entry("a")))
    seed(ocx, kdocs.ref("root"))

    assert update(ocx).returncode == 0
    report = why(ocx)
    assert_verified(layer_of(report, kdocs, "u"))
    assert not [
        d
        for d in report.get("dropped_policies", [])
        if d["scope"] == _PACKAGE_POLICY_SCOPE
    ]


# ---------------------------------------------------------------------------
# Policy edits after acceptance (ADR 7.11.5)
# ---------------------------------------------------------------------------


def test_host_policy_tightened_takes_effect_at_next_update_and_sync(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("org", "")
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("org"))
    assert update(ocx).returncode == 0
    accepted = accepted_digest(ocx, kdocs, "org")

    host(ocx, key_signing, policy(kdocs.scope("org"), key_signing.entry()))
    # A load never re-judges accepted state.
    assert accepted_digest(ocx, kdocs, "org") == accepted
    refused = update(ocx)

    assert_refused(refused, 81, "document_signature_required")
    assert accepted_digest(ocx, kdocs, "org") == accepted, (
        "the refused refresh keeps the accepted chain"
    )


def test_signatures_required_after_acceptance_stops_use_until_update_and_sync(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("org", "")
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("org"))
    assert update(ocx).returncode == 0

    host(
        ocx,
        key_signing,
        required(kdocs.registry),
        policy(kdocs.scope("org"), key_signing.entry()),
    )
    report = why(ocx)
    assert report.get("fallback") or report["source_kind"] != "chain", (
        "a layer accepted without a recorded pass is not used where signatures are required (ADR 7.11.5)"
    )
    assert_refused(update(ocx), 81, "document_signature_required")

    kdocs.push("org", "", sign="a")  # same document, now signed
    assert update(ocx).returncode == 0
    restored = why(ocx)
    assert not restored.get("fallback")
    assert_verified(layer_of(restored, kdocs, "org"))


def test_signed_layer_cannot_lower_a_host_local_signatures_setting(
    kdocs: Docs,
    key_signing: Signing,
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    package = make_package(ocx, f"{unique_repo}_pkg", "1.0.0", tmp_path)
    kdocs.push(
        "org", f'[registries."{kdocs.registry}"]\nsignatures = "off"\n', sign="a"
    )
    host(
        ocx,
        key_signing,
        required(kdocs.registry),
        policy(kdocs.scope("org"), key_signing.entry()),
    )
    seed(ocx, kdocs.ref("org"))
    assert update(ocx).returncode == 0

    # The layer's `off` must not relax the host-local `required` for packages.
    pulled = ocx.run("package", "pull", package.short, check=False)
    assert pulled.returncode != 0, (
        "an unsigned package must still be refused under the host-local `required`"
    )


# ---------------------------------------------------------------------------
# A moved root stays guarded by the policy of the line that named it
# ---------------------------------------------------------------------------


def _move_and_retag(ocx: OcxRunner, docs: Docs, key_signing: Signing) -> None:
    """`config upgrade` moves to a signed successor; a later signed refresh stays verified, an unsigned retag is refused."""
    upgrade = ocx.run("config", "upgrade", check=False)
    assert upgrade.returncode == 0, upgrade.stderr
    report = json.loads(upgrade.stdout)
    assert report["status"] == "moved"
    assert report["verified_by"], "the move records who signed the accepted root"

    docs.push("next", '[registry]\ndefault = "second.example"\n', sign="a")
    assert update(ocx).returncode == 0
    assert_verified(layer_of(why(ocx), docs, "next"))
    accepted = accepted_digest(ocx, docs, "next")

    docs.retag_raw("next", '[registry]\ndefault = "evil.example"\n')
    assert_refused(update(ocx), 81, "document_signature_required")
    assert accepted_digest(ocx, docs, "next") == accepted


def test_legacy_payload_policy_covers_successor(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("next", "", sign="a")
    chains.push_legacy_line(
        ocx,
        kdocs.ref("flat", "1"),
        kdocs.dir,
        successor=kdocs.ref("next"),
        extra=policy(kdocs.scope("next"), key_signing.entry()),
    )
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("flat", "1"))

    check = ocx.run("config", "upgrade", "--check")
    assert json.loads(check.stdout)["verified_by"], (
        "`--check` reports who signed the candidate root"
    )
    upgrade = ocx.run("config", "upgrade", check=False)
    assert upgrade.returncode == 0, upgrade.stderr
    assert json.loads(upgrade.stdout)["verified_by"]


def test_legacy_payload_policy_refuses_unsigned_successor(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("next", "")
    chains.push_legacy_line(
        ocx,
        kdocs.ref("flat", "1"),
        kdocs.dir,
        successor=kdocs.ref("next"),
        extra=policy(kdocs.scope("next"), key_signing.entry()),
    )
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("flat", "1"))

    upgrade = ocx.run("config", "upgrade", check=False)
    # An unverifiable candidate is not offered (7.8.2): `unreadable`, exit 0, naming the missing signature.
    assert upgrade.returncode == 0, upgrade.stderr
    report = json.loads(upgrade.stdout)
    assert report["status"] == "unreadable"
    assert "needs a signature" in report["reason"]
    assert not (chain_dir(ocx) / "current.toml").exists(), (
        "a refused move leaves the host unmoved"
    )


def test_moved_root_stays_verified_under_legacy_line_policy(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("next", "", sign="a")
    chains.push_legacy_line(
        ocx,
        kdocs.ref("flat", "1"),
        kdocs.dir,
        successor=kdocs.ref("next"),
        extra=policy(kdocs.scope("next"), key_signing.entry()),
    )
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("flat", "1"))

    _move_and_retag(ocx, kdocs, key_signing)


def test_directly_seeded_moved_root_stays_verified_under_seed_policy(
    kdocs: Docs, key_signing: Signing, ocx: OcxRunner
) -> None:
    kdocs.push("next", "", sign="a")
    kdocs.push(
        "seed",
        f'[[successor]]\nsource = "{kdocs.ref("next")}"\n'
        + policy(kdocs.scope("next"), key_signing.entry()),
    )
    host(ocx, key_signing)
    seed(ocx, kdocs.ref("seed"))

    _move_and_retag(ocx, kdocs, key_signing)


# ---------------------------------------------------------------------------
# P4: a registry without the Referrers API
# ---------------------------------------------------------------------------


def test_document_signature_found_on_registry_without_referrers_api(
    ocx: OcxRunner,
    mirror_registry: str,
    unique_repo: str,
    tmp_path: Path,
    key_signing: Signing,
) -> None:
    """`registry:2` has no Referrers API: the signature is written to and read from the fallback tag."""
    ocx.env["OCX_INSECURE_REGISTRIES"] = f"{ocx.registry},{mirror_registry}"
    legacy = Docs(ocx, unique_repo, tmp_path, key_signing, registry=mirror_registry)
    legacy.push("org", "", sign="a")
    digest = legacy.digest("org")

    status, _ = list_referrers(mirror_registry, legacy.repo("org"), digest)
    assert status == 404, "the fixture registry must be one without the Referrers API"
    assert fetch_manifest_digest(
        mirror_registry, legacy.repo("org"), referrers_fallback_tag(digest)
    ), "the signature must be reachable through the referrers fallback tag"

    host(ocx, key_signing, policy(legacy.scope("org"), key_signing.entry()))
    seed(ocx, legacy.ref("org"))
    result = update(ocx)

    assert result.returncode == 0, result.stderr
    assert_verified(layer_of(why(ocx), legacy, "org"))
