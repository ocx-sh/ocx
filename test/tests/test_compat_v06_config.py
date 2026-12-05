# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""0.6.x compatibility of the config side of patch_config_v2: the previous release keeps working.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` section 11 (wire formats, host
state, a new binary with only old configuration, residual risks), 9.7 (slugs and exit codes)
and 15.9. The previous release comes from the ``previous_ocx`` fixture and shares ``OCX_HOME``
and the registry with the new binary; its spelling is ``ocx package install`` and
``ocx package exec -p <platform> <ref> -- <cmd>``, with no ``config list``.The deep-tier matrix runs the first three cases (``MATRIX``) on 0.6.0 to 0.6.8: a version joins
when ``OCX_TEST_PREVIOUS_OCX_<version>`` names its binary. The background refresh tick needs a
terminal on stderr and is not driven here.
"""

from __future__ import annotations

import json
import os
import subprocess
from collections.abc import Callable
from pathlib import Path
from typing import Any

import pytest

from src import chains, documents, previous_release
from src import registry as reg
from src.helpers import make_package
from src.runner import OcxRunner, PackageInfo, current_platform

pytestmark = pytest.mark.command(
    "config_setup", "config_update", "config_upgrade", "config_push", "config_test"
)

PreviousOcx = Callable[[str | None], OcxRunner]

RELEASES = ("0.6.0", "0.6.2", "0.6.3", "0.6.5", "0.6.8")


def _matrix() -> list[Any]:
    params: list[Any] = [pytest.param(None, id="pinned")]
    for version in RELEASES:
        if os.environ.get(f"{previous_release.PATH_ENV}_{version.replace('.', '_')}"):
            params.append(pytest.param(version, id=version))
    return params


MATRIX = _matrix()

_KEYLESS_SIGNER = '{ kind = "keyless", identity = "ci@corp.example", oidc_issuer = "https://token.corp.example" }'
_COMPANION_VAR = "COMPAT_CFG_COMPANION"

# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


def _ref(ocx: OcxRunner, repo: str, tag: str) -> str:
    return f"{ocx.registry}/{repo}:{tag}"


def _default_registry(host: str) -> str:
    """A payload that makes the applied configuration observable through `_effective_default`."""
    return f'[registry]\ndefault = "{host}"\n'


def _effective_default(runner: OcxRunner) -> str:
    """Combined output of a failing install with `OCX_DEFAULT_REGISTRY` dropped: names the configured default."""
    env = {k: v for k, v in runner.env.items() if k != "OCX_DEFAULT_REGISTRY"}
    result = subprocess.run(
        [str(runner.binary), "package", "install", "nonexistent_pkg_ocx_test:0"],
        capture_output=True,
        encoding="utf-8",
        env=env,
        stdin=subprocess.DEVNULL,
        check=False,
    )
    return result.stdout + result.stderr


def _seed(ref: str, *runners: OcxRunner) -> None:
    """Seed every runner through `OCX_MANAGED_CONFIG` (the seed is never written to `config.toml`)."""
    for runner in runners:
        chains.seed_managed(runner, ref)


def _managed_dir(ocx: OcxRunner) -> Path:
    return ocx.ocx_home / "state" / "managed-config"


def _chain_dir(ocx: OcxRunner) -> Path:
    return ocx.ocx_home / "state" / "config-chain"


def _tree(path: Path) -> dict[str, bytes]:
    if not path.exists():
        return {}
    return {
        str(p.relative_to(path)): p.read_bytes()
        for p in sorted(path.rglob("*"))
        if p.is_file()
    }


def _policy(scope: str) -> str:
    return f'\n[[trust.policy]]\nscope = "{scope}"\nsigners = [{_KEYLESS_SIGNER}]\n'


def _successor(source: str) -> str:
    return f'\n[[successor]]\nsource = "{source}"\n'


def _plain(runner: OcxRunner, *args: str) -> subprocess.CompletedProcess[str]:
    """Run without `--format`, never raising: the previous release is only asked for an exit code and text."""
    return runner.run(*args, format=None, check=False)


def _exec_hello(old: OcxRunner, ref: str) -> subprocess.CompletedProcess[str]:
    return _plain(old, "package", "exec", "-p", current_platform(), ref, "--", "hello")


def _tool_package(
    ocx: OcxRunner, repo: str, tmp_path: Path, tag: str = "1.0.0"
) -> PackageInfo:
    """A package published to the registry only (`index=False`); its PATH entry is public, which 0.6.x `package exec` needs."""
    return make_package(ocx, repo, tag, tmp_path, index=False)


# ---------------------------------------------------------------------------
# the legacy payload with `[[successor]]` and a scoped `[[trust.policy]]`
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("version", MATRIX)
def test_previous_applies_legacy_payload_with_successor_and_scoped_trust_policy(
    ocx: OcxRunner,
    previous_ocx: PreviousOcx,
    unique_repo: str,
    tmp_path: Path,
    version: str | None,
) -> None:
    """ADR 11.1 rows 1 and 2: a 0.6.x host ignores `[[successor]]` silently and applies the policy to verification."""
    old = previous_ocx(version)
    scope = f"{ocx.registry}/{unique_repo}_v2"
    successor = _ref(ocx, f"{unique_repo}_v2/leaf", "1.0.0")
    documents.push_config_v2(ocx, successor, "", tmp_path / "v2")
    body = _successor(successor) + _policy(scope)
    flat = _ref(ocx, f"{unique_repo}_flat", "1")
    pushed = documents.push_config_v2(ocx, flat, body, tmp_path / "flat", legacy=True)
    assert pushed.returncode == 0, pushed.stderr
    in_scope = _tool_package(ocx, f"{unique_repo}_v2/pkg", tmp_path)
    outside = _tool_package(ocx, f"{unique_repo}_control", tmp_path)

    setup = _plain(old, "config", "setup", "--managed-config", flat)
    assert setup.returncode == 0, setup.stderr
    assert setup.stderr.strip() == "", "the unknown array is ignored without a log line"
    update = _plain(old, "config", "update")
    assert update.returncode == 0, update.stderr
    assert "successor" not in update.stderr.lower(), update.stderr
    snapshot = (_managed_dir(ocx) / "config.toml").read_text(encoding="utf-8")
    assert "[[successor]]" in snapshot, "the snapshot keeps the payload as published"
    probe = tmp_path / "payload.toml"
    probe.write_text(body, encoding="utf-8")
    parsed = _plain(old, "config", "test", str(probe))
    assert parsed.returncode == 0, parsed.stderr

    # An unsigned package: 79 once the policy matched (identity resolved, no signature
    # found), 64 `no trusted identity` when no policy covers it.
    covered = _plain(old, "package", "verify", "-p", current_platform(), in_scope.fq)
    assert covered.returncode == 79, covered.stderr
    uncovered = _plain(old, "package", "verify", "-p", current_platform(), outside.fq)
    assert uncovered.returncode == 64, uncovered.stderr


# ---------------------------------------------------------------------------
# a 0.6.x host seeded with a `config.v2` reference
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("version", MATRIX)
def test_previous_seeded_with_config_v2_fails_65_and_writes_no_seed(
    ocx: OcxRunner,
    previous_ocx: PreviousOcx,
    unique_repo: str,
    tmp_path: Path,
    version: str | None,
) -> None:
    """ADR 11.1 row 3: no tar+gzip layer, exit 65, and no seed (fence or snapshot) is written."""
    old = previous_ocx(version)
    v2 = _ref(ocx, f"{unique_repo}_v2", "1.0.0")
    documents.push_config_v2(ocx, v2, "", tmp_path / "v2")

    result = _plain(old, "config", "setup", "--managed-config", v2)

    assert result.returncode == 65, result.stderr
    assert "layer" in result.stderr.lower(), result.stderr
    config = ocx.ocx_home / "config.toml"
    assert not config.exists() or "[managed]" not in config.read_text(encoding="utf-8")
    assert not _managed_dir(ocx).exists(), "no snapshot is written"


def test_previous_required_seed_with_config_v2_and_no_snapshot_fails_78(
    ocx: OcxRunner, previous_ocx: PreviousOcx, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.1 row 3: a fresh host with `required = true` fails 78 on every command that loads the tier."""
    old = previous_ocx(None)
    v2 = _ref(ocx, f"{unique_repo}_v2", "1.0.0")
    documents.push_config_v2(ocx, v2, "", tmp_path / "v2")
    chains.write_home_config(ocx, f'[managed]\nsource = "{v2}"\nrequired = true\n')

    result = _plain(old, "package", "install", "nonexistent_pkg_ocx_test:0")

    assert result.returncode == 78, result.stderr


# ---------------------------------------------------------------------------
# Platform manifest annotations
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("version", MATRIX)
def test_previous_installs_annotated_platform_manifest(
    ocx: OcxRunner,
    previous_ocx: PreviousOcx,
    unique_repo: str,
    tmp_path: Path,
    version: str | None,
) -> None:
    """ADR 11.1 row 'Platform manifest annotations', 7.10.4: installs and runs, behind an index and as a bare manifest."""
    old = previous_ocx(version)
    pkg = _tool_package(ocx, unique_repo, tmp_path)
    platform_digest = reg.fetch_platform_manifest_digest(
        ocx.registry, pkg.repo, pkg.tag
    )
    raw, _ = reg.fetch_manifest_raw(ocx.registry, pkg.repo, platform_digest)
    annotations = json.loads(raw).get("annotations", {})
    assert annotations.get(documents.VERSION_ANNOTATION) == "1.0.0", (
        "the new binary writes the version annotation by default"
    )
    reg.put_manifest(ocx.registry, pkg.repo, "bare", raw, documents.IMAGE_MANIFEST)

    for tag in ("1.0.0", "bare"):  # behind an index, then as a bare image manifest
        ref = _ref(ocx, pkg.repo, tag)
        installed = _plain(old, "package", "install", "-p", pkg.platform, ref)
        assert installed.returncode == 0, f"{tag}: {installed.stderr}"
        ran = _exec_hello(old, ref)
        assert ran.returncode == 0, f"{tag}: {ran.stderr}"
        assert pkg.marker in ran.stdout, f"{tag}: {ran.stdout}"


# ---------------------------------------------------------------------------
# A host that moved, and lines that turn into `config.v2`
# ---------------------------------------------------------------------------


def test_moved_host_previous_binary_uses_flat_line(
    ocx: OcxRunner, previous_ocx: PreviousOcx, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 7.8.4, 11.2: a 0.6.x binary on a moved home reads the legacy snapshot; the chain state stays."""
    successor = _ref(ocx, f"{unique_repo}_next", "1.0.0")
    documents.push_config_v2(
        ocx, successor, _default_registry("next.example"), tmp_path / "next"
    )
    flat = _ref(ocx, f"{unique_repo}_flat", "1")
    chains.push_legacy_line(
        ocx,
        flat,
        tmp_path / "flat",
        successor=successor,
        extra=_default_registry("flat.example"),
    )
    old = previous_ocx(None)
    _seed(flat, ocx, old)
    assert ocx.run("config", "update").returncode == 0
    moved = ocx.json("config", "upgrade")
    assert moved["status"] == "moved", moved
    assert "next.example" in _effective_default(ocx), "the new binary applies the chain"
    chain_before = _tree(_chain_dir(ocx))
    assert chain_before, "the move is recorded in state/config-chain"

    refreshed = _plain(old, "config", "update")

    assert refreshed.returncode == 0, refreshed.stderr
    seen = _effective_default(old)
    assert "flat.example" in seen and "next.example" not in seen, seen
    assert _tree(_chain_dir(ocx)) == chain_before, "0.6.x does not touch the chain"


def test_previous_follows_line_whose_newest_tag_is_config_v2(
    ocx: OcxRunner, previous_ocx: PreviousOcx, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.1 row 4: a publisher that bypasses the kind guard makes `config update` exit 65; the snapshot stays."""
    repo = f"{unique_repo}_line"
    line = _ref(ocx, repo, "stable")
    chains.push_legacy_line(
        ocx, line, tmp_path / "flat", extra=_default_registry("flat.example")
    )
    old = previous_ocx(None)
    _seed(line, ocx, old)
    assert _plain(old, "config", "update").returncode == 0
    snapshot = _tree(_managed_dir(ocx))
    assert snapshot, "the legacy snapshot is persisted"

    documents.push_raw_document(ocx.registry, repo, "# v2\n", tag="stable")
    result = _plain(old, "config", "update")

    assert result.returncode == 65, result.stderr
    assert _tree(_managed_dir(ocx)) == snapshot, "the snapshot is kept"
    assert "flat.example" in _effective_default(old), (
        "the applied configuration is unchanged"
    )


def test_previous_update_against_repository_with_legacy_and_v2_tags(
    ocx: OcxRunner, previous_ocx: PreviousOcx, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.1 rows 3 and 4: one repository, a legacy tag and a `config.v2` tag; the guard is per tag."""
    repo = f"{unique_repo}_both"
    legacy = _ref(ocx, repo, "1")
    v2 = _ref(ocx, repo, "2.0.0")
    chains.push_legacy_line(
        ocx, legacy, tmp_path / "flat", extra=_default_registry("flat.example")
    )
    pushed = documents.push_config_v2(ocx, v2, "", tmp_path / "v2", check=False)
    assert pushed.returncode == 0, (
        "the kind guard refuses a tag that holds a package, not a sibling tag"
    )

    old = previous_ocx(None)
    _seed(legacy, ocx, old)
    followed = _plain(old, "config", "update")
    assert followed.returncode == 0, followed.stderr
    assert "flat.example" in _effective_default(old)
    snapshot = _tree(_managed_dir(ocx))

    _seed(v2, old)
    refused = _plain(old, "config", "update")
    assert refused.returncode == 65, refused.stderr
    assert _tree(_managed_dir(ocx)) == snapshot, "the failed update changes nothing"


def test_previous_ignores_facts_and_sources_in_shared_local_config(
    ocx: OcxRunner, previous_ocx: PreviousOcx, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.2: `[facts]` and `patches.sources` in a shared `$OCX_HOME/config.toml` are unknown keys to 0.6.x."""
    pkg = _tool_package(ocx, unique_repo, tmp_path)
    chains.write_facts(
        ocx, {"site": "lab"}, sources=[_ref(ocx, f"{unique_repo}_rules", "1.0.0")]
    )
    old = previous_ocx(None)

    installed = _plain(old, "package", "install", "-p", pkg.platform, pkg.fq)
    ran = _exec_hello(old, pkg.fq)

    assert installed.returncode == 0, installed.stderr
    assert ran.returncode == 0, ran.stderr
    assert pkg.marker in ran.stdout
    for text in (installed.stderr, ran.stderr):
        # The repository name embeds the test name, so judge the text without it.
        words = text.replace(unique_repo, "").replace(str(tmp_path), "").lower()
        assert "facts" not in words and "sources" not in words, text


# ---------------------------------------------------------------------------
# A new binary with only old configuration (ADR 11.3)
# ---------------------------------------------------------------------------


def _publish_v1_descriptor_world(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> PackageInfo:
    """A base package, an env-only companion and a v1 descriptor naming it, reachable through `$OCX_HOME/config.toml`."""
    companion_repo = f"{unique_repo}_companion"
    make_package(
        ocx,
        companion_repo,
        "1.0.0",
        tmp_path,
        bins=[],
        platform="any",
        env=[
            {
                "key": _COMPANION_VAR,
                "type": "constant",
                "value": "descriptor-world",
                "visibility": "public",
            }
        ],
    )
    base = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    chains.write_home_config(
        ocx,
        f'[patches]\nregistry = "{ocx.registry}/p{unique_repo}"\nrequired = true\n',
    )
    descriptor = tmp_path / "descriptor.json"
    descriptor.write_text(
        json.dumps(
            {
                "version": 1,
                "rules": [
                    {
                        "match": "*",
                        "packages": [_ref(ocx, companion_repo, "1.0.0")],
                    }
                ],
            }
        )
    )
    published = ocx.plain("patch", "publish", "--descriptor", str(descriptor), base.fq)
    assert published.returncode == 0, published.stderr
    return base


def test_new_binary_with_only_legacy_config_matches_today(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.3: fold, descriptors, freeze version 2 and stderr as today; nothing of the second generation appears."""
    base = _publish_v1_descriptor_world(ocx, unique_repo, tmp_path)
    payload = _default_registry("flat.example")
    flat = _ref(ocx, f"{unique_repo}_flat", "1")
    chains.push_legacy_line(ocx, flat, tmp_path / "flat", extra=payload)
    chains.seed_managed(ocx, flat)

    update = ocx.plain("config", "update")
    assert update.returncode == 0, update.stderr
    assert (_managed_dir(ocx) / "config.toml").read_text(encoding="utf-8") == payload, (
        "the snapshot is the published payload, as today"
    )
    assert not _chain_dir(ocx).exists(), (
        f"a legacy seed with no successor writes no chain state: {sorted(_chain_dir(ocx).rglob('*'))}"
    )
    assert "flat.example" in _effective_default(ocx), "the managed tier folds as today"

    installed = ocx.plain("package", "install", base.short)
    assert installed.returncode == 0, installed.stderr
    env = {e["key"]: e for e in ocx.json("package", "env", base.short)["items"]}
    assert env[_COMPANION_VAR]["value"] == "descriptor-world", (
        "descriptors still compose"
    )

    frozen = ocx.run("--global", "patch", "freeze")
    snapshot = json.loads(Path(json.loads(frozen.stdout)["path"]).read_text())
    assert snapshot["version"] == 2, "a v1-world freeze writes version 2"

    for result in (update, installed, frozen):
        stderr = result.stderr.lower()
        assert "successor" not in stderr and "ignored" not in stderr, result.stderr


def test_new_binary_ignores_header_keys_in_legacy_payload(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.3: `extends`, `requires`, `[facts]` and `patches.sources` in a flat payload are ignored, silently."""
    payload = (
        'extends = ["example.invalid/org/base:1"]\n'
        'requires = { ocx = ">=99.0.0" }\n'
        + _default_registry("legacy.example")
        + '[facts]\nsite = "lab"\n'
        + '[patches]\nsources = ["example.invalid/rules:1"]\n'
    )
    repo = f"{unique_repo}_flat"
    # `config push --legacy-package` refuses these keys (65), so the payload goes in by hand.
    reg.push_raw_config_package(ocx.registry, repo, "1", payload.encode())
    chains.seed_managed(ocx, _ref(ocx, repo, "1"))

    update = ocx.plain("config", "update")

    assert update.returncode == 0, update.stderr
    stderr = update.stderr.lower()
    for word in ("extends", "requires", "facts", "sources", "needs ocx"):
        assert word not in stderr, update.stderr
    assert (_managed_dir(ocx) / "config.toml").read_text(encoding="utf-8") == payload
    assert not _chain_dir(ocx).exists()
    assert "legacy.example" in _effective_default(ocx), (
        "the rest of the payload applies"
    )

    candidate = tmp_path / "candidate.toml"
    candidate.write_text(payload, encoding="utf-8")
    # `config test --legacy-package` previews `config push --legacy-package`, which refuses the header keys (ADR 7.14).
    refused = ocx.run("config", "test", "--legacy-package", str(candidate), check=False)
    assert refused.returncode == 65, f"{refused.stdout}\n{refused.stderr}"
    assert "extends" in refused.stdout + refused.stderr


def test_config_v2_seed_leaves_managed_config_dir_untouched(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """ADR 11.2, 7.9: a host seeded directly with `config.v2` never writes `state/managed-config/`."""
    v2 = _ref(ocx, f"{unique_repo}_v2", "1.0.0")
    documents.push_config_v2(
        ocx, v2, _default_registry("next.example"), tmp_path / "v2"
    )
    legacy = _ref(ocx, f"{unique_repo}_flat", "1")
    chains.push_legacy_line(
        ocx, legacy, tmp_path / "flat", extra=_default_registry("flat.example")
    )

    _seed(v2, ocx)
    assert ocx.run("config", "update").returncode == 0
    assert (_chain_dir(ocx) / "current.toml").is_file(), "the chain is live"
    assert not _managed_dir(ocx).exists(), "no legacy snapshot is written for a v2 seed"

    _seed(legacy, ocx)
    assert ocx.run("config", "update").returncode == 0
    snapshot = _tree(_managed_dir(ocx))
    assert snapshot, "a legacy seed does write it"

    _seed(v2, ocx)
    assert ocx.run("config", "update").returncode == 0
    assert _tree(_managed_dir(ocx)) == snapshot, (
        "a v2 seed leaves an existing snapshot as it was"
    )


# ---------------------------------------------------------------------------
# A 0.6.x `ocx clean` on a shared home
# ---------------------------------------------------------------------------


def test_previous_clean_leaves_chain_state_and_pins(
    ocx: OcxRunner,
    previous_ocx: PreviousOcx,
    rule_set_repo: Any,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """ADR 11.2: 0.6.x `clean` removes only `state/projects/<key>/`; chain state and pin files survive."""
    companion_repo = f"{unique_repo}_companion"
    companion = make_package(
        ocx,
        companion_repo,
        "1.0.0",
        tmp_path,
        bins=[],
        platform="any",
        env=[
            {
                "key": _COMPANION_VAR,
                "type": "constant",
                "value": "v2-world",
                "visibility": "public",
            }
        ],
    )
    rules = rule_set_repo.push(
        documents.rule_set(
            documents.rule(
                "all",
                [companion.fq],
                [documents.condition("package:identifier", "glob", "*")],
            )
        )
    )
    successor = _ref(ocx, f"{unique_repo}_next", "1.0.0")
    documents.push_config_v2(
        ocx, successor, chains.toml_sources([rules]), tmp_path / "next"
    )
    flat = _ref(ocx, f"{unique_repo}_flat", "1")
    chains.push_legacy_line(ocx, flat, tmp_path / "flat", successor=successor)
    old = previous_ocx(None)
    _seed(flat, ocx, old)
    assert ocx.run("config", "update").returncode == 0
    assert ocx.json("config", "upgrade")["status"] == "moved"
    assert ocx.run("patch", "sync").returncode == 0

    state = ocx.ocx_home / "state"
    watched = (
        "config-chain",
        "patch-rule-sets",
        "patch-companions",
        "patch-descriptors",
    )
    before = {name: _tree(state / name) for name in watched}
    assert before["config-chain"], "setup: a chain is recorded"
    assert before["patch-rule-sets"], "setup: the rule set is pinned"

    cleaned = _plain(old, "clean")

    assert cleaned.returncode == 0, cleaned.stderr
    assert {name: _tree(state / name) for name in watched} == before
