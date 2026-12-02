# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for ``ocx package inspect --closure``.

Covers the metadata-only dependency closure walker: the single top-level
``closure`` object (``closure.deps`` — transitive dependencies in
transitive-closure order, root excluded; ``closure.surface.{interface,
private}`` — the two symmetric admitted-projection summaries; and
``closure.conflicts``), offline-after-warm, the offline fail-closed contract
for an un-warmed dependency, image-index platform selection, and diamond
dedup (each shared dep listed exactly once, both in JSON ``closure.deps`` and
in the flat plain ``deps`` section — no ``(*)`` marker, no nesting).

Exit codes per quality-rust-exit_codes.md:
    0  = Success
    81 = PolicyBlocked (offline + a closure-reachable blob absent locally)
"""
from __future__ import annotations

import re
from pathlib import Path

import pytest

from src import OcxRunner
from src.helpers import inspect_entry, make_package, make_package_with_entrypoints
from src.registry import fetch_platform_manifest_digest
from src.runner import PackageInfo

pytestmark = pytest.mark.command("package_inspect")


def _dep_entry(ocx: OcxRunner, pkg: PackageInfo, *, visibility: str) -> dict:
    """Build a digest-pinned dependency descriptor for `make_package(dependencies=...)`."""
    digest = fetch_platform_manifest_digest(ocx.registry, pkg.repo, pkg.tag)
    return {"identifier": f"{pkg.fq}@{digest}", "visibility": visibility}


def _node(deps: list[dict], repo: str) -> dict:
    """Find the one closure['deps'] node whose identifier names `repo`."""
    matches = [n for n in deps if f"/{repo}:" in n["identifier"] or f"/{repo}@" in n["identifier"]]
    assert len(matches) == 1, f"expected exactly one node for {repo!r}, got {matches}"
    return matches[0]


def _env_keys_for_repo(env: list[dict], repo: str) -> set[str]:
    """Env keys attributed to the package whose identifier names `repo`."""
    return {
        entry["key"]
        for entry in env
        if f"/{repo}:" in entry["package"] or f"/{repo}@" in entry["package"]
    }


def _tree_node_line_count(stdout: str, label: str) -> int:
    """Count plain-tree lines whose *label* (not just some substring of the
    line) is exactly `label`. Every dependency leaf also carries a digest
    annotation embedding its full identifier, which itself contains the
    repo's short name as a substring — a whole-output substring count would
    double-count a single leaf line. Anchor on the tree connector
    (``── ``) immediately preceding the label and the `` · `` annotation
    separator immediately following it, which only the label position
    satisfies.
    """
    pattern = re.compile(rf"── {re.escape(label)} ·")
    return len(pattern.findall(stdout))


def test_inspect_closure_closure_and_surface(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """``closure.deps`` lists every transitive dependency (public + sealed)
    but never the root; both ``closure.surface.interface`` and
    ``closure.surface.private`` admit only the public dep — sealed has
    neither the interface nor the private axis set.
    """
    dep_public = make_package(
        ocx, f"{unique_repo}_pub", "1.0.0", tmp_path, binaries=["pub-bin"]
    )
    dep_sealed = make_package(
        ocx, f"{unique_repo}_sealed", "1.0.0", tmp_path, binaries=["sealed-bin"]
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],  # declared-empty root claim keeps interface_binaries_complete True
        dependencies=[
            _dep_entry(ocx, dep_public, visibility="public"),
            _dep_entry(ocx, dep_sealed, visibility="sealed"),
        ],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    deps = data["closure"]["deps"]
    assert len(deps) == 2, deps
    assert not any(f"/{unique_repo}:" in d["identifier"] for d in deps), (
        "the root must never appear in closure.deps"
    )
    for dep in deps:
        assert "@sha256:" in dep["identifier"], (
            f"a closure node is a resolved artifact, never a bare tag: {dep['identifier']}"
        )
        assert "digest" not in dep, (
            f"no separate digest key — it could only repeat the tail of identifier: {dep}"
        )

    pub_node = _node(deps, f"{unique_repo}_pub")
    assert pub_node["effective_visibility"] == "public"
    assert pub_node["binaries"] == ["pub-bin"]

    sealed_node = _node(deps, f"{unique_repo}_sealed")
    assert sealed_node["effective_visibility"] == "sealed"
    assert sealed_node["binaries"] == ["sealed-bin"], "closure.deps lists the sealed dep's own claim"

    interface = data["closure"]["surface"]["interface"]
    binary_names = {(b["name"], b["package"]) for b in interface["binaries"]}
    assert ("pub-bin", pub_node["identifier"]) in binary_names
    assert not any(name == "sealed-bin" for name, _ in binary_names), (
        "sealed dep must be excluded from the interface surface (node admission gate)"
    )
    assert interface["binaries_complete"] is True
    assert data["closure"]["conflicts"] == {"entrypoints": [], "repositories": []}

    # The private surface's node admission gate is `has_private()` (true for
    # PUBLIC | PRIVATE). A public dep crosses both axes — admitted to
    # interface AND private. A sealed dep has neither axis set, so it is
    # excluded from private too, same as it is from interface.
    private = data["closure"]["surface"]["private"]
    private_binary_names = {(b["name"], b["package"]) for b in private["binaries"]}
    assert ("pub-bin", pub_node["identifier"]) in private_binary_names, (
        "a public dep crosses both axes — admitted to interface AND private"
    )
    assert not any(name == "sealed-bin" for name, _ in private_binary_names), (
        "sealed dep must be excluded from the private surface too (neither axis set)"
    )

    # The env summary lists the public env keys each admitted node exposes,
    # attributed to its package with the modifier kind. Sealed deps contribute
    # nothing to the interface surface — the same node-admission gate
    # binaries/entrypoints use.
    for entry in interface["env"]:
        assert entry["kind"] in ("path", "constant"), entry
    assert "PATH" in _env_keys_for_repo(interface["env"], unique_repo), (
        "root's public PATH must be summarized on the interface surface"
    )
    assert "PATH" in _env_keys_for_repo(interface["env"], f"{unique_repo}_pub"), (
        "an interface-admitted dep's public env keys are summarized"
    )
    assert not _env_keys_for_repo(interface["env"], f"{unique_repo}_sealed"), (
        "a sealed dep's env vars must not reach the interface surface"
    )


def test_inspect_closure_offline_after_warm_matches_online(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Goals 4+5 acceptance: a warm ``--closure`` walk persists every closure
    blob to local CAS, so a subsequent ``--offline`` walk yields an identical
    ``closure`` object purely from cache.
    """
    dep = make_package(ocx, f"{unique_repo}_dep", "1.0.0", tmp_path)
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    online = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    offline_result = ocx.run("--offline", "package", "inspect", "--closure", root.short, format="json")
    assert offline_result.returncode == 0, offline_result.stderr
    import json as _json

    offline = inspect_entry(_json.loads(offline_result.stdout), root.short)

    assert offline["closure"] == online["closure"]


def test_inspect_closure_offline_unwarmed_dep_exits_81(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A dependency never walked (config blob absent locally) fails closed
    under ``--offline`` even though the root's own metadata is cached.

    ``--resolve`` warms the root; a never-walked dep still fails closed.
    """
    dep = make_package(ocx, f"{unique_repo}_dep", "1.0.0", tmp_path)
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    # Warm the root's own manifest+config blob (not the dep's — plain
    # `--resolve` never walks declared dependencies).
    ocx.json("package", "inspect", "--resolve", root.short)

    result = ocx.run(
        "--offline", "package", "inspect", "--closure", root.short,
        format=None, check=False,
    )

    assert result.returncode == 81, (
        f"expected 81 (PolicyBlocked), got {result.returncode}\nstderr: {result.stderr}"
    )


def test_inspect_closure_image_index_root_selects_platform(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """``--closure`` on an image-index reference (no ``-p``) platform-selects
    and yields the Resolved body (``platform`` + ``resolution``) with the
    closure attached — never the metadata-less Candidates body.
    """
    dep = make_package(ocx, f"{unique_repo}_dep", "1.0.0", tmp_path)
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    assert "candidates" not in data
    assert "platform" in data
    assert "resolution" in data
    assert len(data["closure"]["deps"]) == 1, "one dependency — the root is excluded"


def test_inspect_closure_diamond_lists_shared_dep_once(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Diamond (app -> {left, right} -> leaf): the shared leaf appears exactly
    once in ``closure.deps`` (deduped), and the flat plain ``deps`` section
    carries no ``(*)`` marker — a flat list dedups by construction.
    """
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path)
    left = make_package(
        ocx, f"{unique_repo}_left", "1.0.0", tmp_path,
        dependencies=[_dep_entry(ocx, leaf, visibility="public")],
    )
    right = make_package(
        ocx, f"{unique_repo}_right", "1.0.0", tmp_path,
        dependencies=[_dep_entry(ocx, leaf, visibility="public")],
    )
    app = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        dependencies=[
            _dep_entry(ocx, left, visibility="public"),
            _dep_entry(ocx, right, visibility="public"),
        ],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", app.short), app.short
    )
    deps = data["closure"]["deps"]
    assert len(deps) == 3, deps  # leaf, left, right — app (root) excluded
    leaf_nodes = [n for n in deps if f"/{unique_repo}_leaf:" in n["identifier"]]
    assert len(leaf_nodes) == 1

    plain = ocx.plain("package", "inspect", "--closure", app.short)
    assert "(*)" not in plain.stdout, plain.stdout
    leaf_short_name = f"{unique_repo}_leaf"
    assert _tree_node_line_count(plain.stdout, leaf_short_name) == 1, (
        f"the shared leaf must render exactly once in the flat deps section:\n{plain.stdout}"
    )


def test_inspect_closure_undeclared_binaries_makes_aggregate_incomplete(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """An interface-admitted dep with NO ``binaries`` key (undeclared, not
    scanned) makes ``closure.surface.interface.binaries_complete`` False —
    "couldn't determine != determined zero".
    """
    dep = make_package(
        ocx, f"{unique_repo}_dep", "1.0.0", tmp_path,
        no_bin_scan=True,  # keep the field genuinely absent, not auto-filled
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    dep_node = _node(data["closure"]["deps"], f"{unique_repo}_dep")
    assert "binaries" not in dep_node, "undeclared binaries must be an absent key, not []"
    assert data["closure"]["surface"]["interface"]["binaries_complete"] is False


def test_inspect_closure_declared_empty_binaries_keeps_aggregate_complete(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The tri-state's other arm: an interface-admitted dep with an explicit
    ``"binaries": []`` claim (publisher asserts ZERO binaries — distinct wire
    state from the absent key) renders the node key as ``[]`` and keeps
    ``binaries_complete`` True. Sibling of the undeclared case above.
    """
    dep = make_package(
        ocx, f"{unique_repo}_dep", "1.0.0", tmp_path,
        binaries=[],  # declared empty — asserted zero, not a gap
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    dep_node = _node(data["closure"]["deps"], f"{unique_repo}_dep")
    assert dep_node["binaries"] == [], "declared-empty binaries must be a present [] key, not absent"
    assert data["closure"]["surface"]["interface"]["binaries_complete"] is True


def test_inspect_closure_entrypoints_admitted_to_surface(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A public dep's declared ``entrypoints`` show up as the dep's own
    entrypoint list AND get ``{name, package}`` attribution in
    ``closure.surface.interface.entrypoints``; entrypoints never affect
    ``binaries_complete``.
    """
    dep = make_package_with_entrypoints(
        ocx, f"{unique_repo}_ep", tmp_path, entrypoints=["ep-tool"], tag="1.0.0",
        # Public PATH so Auto bin-scan declares `binaries` (keeps this test
        # isolated from the separate undeclared-binaries case above).
        env=[{
            "key": "PATH", "type": "path", "required": True,
            "value": "${installPath}/bin", "visibility": "public",
        }],
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    dep_node = _node(data["closure"]["deps"], f"{unique_repo}_ep")
    assert dep_node["entrypoints"] == ["ep-tool"]

    interface = data["closure"]["surface"]["interface"]
    assert {"name": "ep-tool", "package": dep_node["identifier"]} in interface["entrypoints"]
    assert interface["binaries_complete"] is True


def test_inspect_closure_integrations_node_list_and_plain_rendering(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """S-010 / C-016: a closure node carries its OWN declared namespace keys
    (no payload — a closure node is not installed, so ``${installPath}`` has
    no value), in lexicographic (``BTreeMap``) order; plain mode names the
    namespace under the tree, never the payload (D15)."""
    dep = make_package(
        ocx, f"{unique_repo}_dep", "1.0.0", tmp_path,
        integrations={
            "com.zzz.second": {"marker": "PAYLOAD_MUST_NOT_APPEAR_7e2c"},
            "com.aaa.first": {"k": "v"},
        },
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    dep_node = _node(data["closure"]["deps"], f"{unique_repo}_dep")
    assert dep_node["integrations"] == ["com.aaa.first", "com.zzz.second"], (
        "a closure node's own integrations must be its declared namespace "
        f"keys, lexicographically ordered — got {dep_node.get('integrations')}"
    )

    plain = ocx.plain("package", "inspect", "--closure", root.short)
    assert plain.returncode == 0, plain.stderr
    assert "com.aaa.first" in plain.stdout, plain.stdout
    assert "com.zzz.second" in plain.stdout, plain.stdout
    assert "PAYLOAD_MUST_NOT_APPEAR_7e2c" not in plain.stdout, plain.stdout


def _digest_of(identifier: str | None) -> str:
    """Extract the ``@sha256:...`` suffix from an identifier, or the whole
    string if none is present.

    Compares by digest rather than the full identifier string so a tag-bearing
    ``repo:tag@digest`` (as `env` reports) matches the same node however inspect
    spells it — the invariant is *which package*, not its string form.
    """
    match = re.search(r"@(sha256:[0-9a-f]+)", identifier or "")
    return match.group(1) if match else (identifier or "")


def _attr_by_digest(items: list[dict]) -> list[tuple[str, str]]:
    """(name, digest) pairs for a surface's binaries/entrypoints attribution."""
    return sorted((item["name"], _digest_of(item.get("package"))) for item in items)


def _integrations_by_digest(items: list[dict]) -> list[tuple[str, str]]:
    """(namespace, digest) pairs for an integrations attribution list.

    One helper for both envelopes: the closure ``SurfaceOut`` shape
    (``{namespace, package}``, D16) and the composed ``EnvVars`` shape
    (``{namespace, package, payload}``, C-014) spell the key the same way, so the
    oracle below compares like with like instead of translating between two
    names for one concept.
    """
    return sorted((item["namespace"], _digest_of(item.get("package"))) for item in items)


def test_inspect_closure_surface_equals_env_and_env_self(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> None:
    """`inspect --closure`'s two surfaces ARE the projections `ocx package env`
    (interface / consumer) and `ocx package env --self` (private / self)
    compose. They share ONE surface algebra (``composer::{dep_admitted,
    carrier_crosses}`` — env vars cross under their declared visibility,
    entry points under ``Entrypoints::IMPLICIT_VISIBILITY`` (interface),
    binaries claims under ``Binaries::IMPLICIT_VISIBILITY`` (public)), so the
    binaries/entrypoints attribution and env-key crossing must match exactly —
    inspect is metadata-only, but the resolution is the same code.

    Shape mirrors the ``deps-app`` manual fixture: ``app`` → ``mid`` (interface),
    ``app`` → ``leaf_a`` (public), ``app`` → ``leaf_b`` (private). ``leaf_b``
    additionally declares its OWN ``private`` env var — the case that would
    diverge if inspect re-derived the env rule (a dependency crosses only its
    interface side, on either surface).
    """
    pub_path = {"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"}

    leaf_a = make_package(
        ocx, f"{unique_repo}_leafa", "1.0.0", tmp_path, bins=["leaf-a"], env=[pub_path],
        integrations={"com.example.leafa": {"note": "from leaf-a"}},
    )
    leaf_b = make_package(
        ocx, f"{unique_repo}_leafb", "1.0.0", tmp_path,
        bins=["leaf-b"],
        env=[
            pub_path,
            {"key": "LEAF_B_SECRET", "type": "constant", "value": "${installPath}/secret", "visibility": "private"},
        ],
    )
    mid = make_package(
        ocx, f"{unique_repo}_mid", "1.0.0", tmp_path,
        bins=["mid"], env=[pub_path],
        dependencies=[_dep_entry(ocx, leaf_a, visibility="interface")],
    )
    app = make_package_with_entrypoints(
        ocx, f"{unique_repo}_app", tmp_path,
        entrypoints=["app"], bins=["app"], tag="1.0.0",
        env=[pub_path, {"key": "APP_HOME", "type": "constant", "value": "${installPath}", "visibility": "public"}],
        dependencies=[
            _dep_entry(ocx, mid, visibility="interface"),
            _dep_entry(ocx, leaf_a, visibility="public"),
            _dep_entry(ocx, leaf_b, visibility="private"),
        ],
        integrations={"com.example.app": {"note": "from app"}},
    )

    # `env` composes from installed packages; install pulls the whole closure.
    ocx.json("package", "install", "--select", app.short)

    surface = inspect_entry(
        ocx.json("package", "inspect", "--closure", app.short), app.short
    )["closure"]["surface"]
    env_consumer = ocx.json("package", "env", app.short)
    env_self = ocx.json("package", "env", "--self", app.short)

    # The invariant: each inspect surface equals the env the composer produces.
    assert _attr_by_digest(surface["interface"]["binaries"]) == _attr_by_digest(env_consumer["binaries"])
    assert _attr_by_digest(surface["interface"]["entrypoints"]) == _attr_by_digest(env_consumer["entrypoints"])
    assert _attr_by_digest(surface["private"]["binaries"]) == _attr_by_digest(env_self["binaries"])
    assert _attr_by_digest(surface["private"]["entrypoints"]) == _attr_by_digest(env_self["entrypoints"])

    # The root's own entry points are interface-only: `--self` bypasses the
    # package's own launchers and calls `bin/` directly, so the composer does
    # not put the root's `launchers/<G>` on PATH there — and must not claim it.
    # The root's `bin/` DOES reach the self surface (its PATH var is `public`).
    priv_bins = {name for name, _ in _attr_by_digest(surface["private"]["binaries"])}
    priv_eps = {name for name, _ in _attr_by_digest(surface["private"]["entrypoints"])}
    iface_eps = {name for name, _ in _attr_by_digest(surface["interface"]["entrypoints"])}
    assert "app" in priv_bins, priv_bins
    assert "app" not in priv_eps, priv_eps
    assert "app" in iface_eps, iface_eps

    # Regression: `leaf_b`'s OWN private var crosses no edge, so it is absent
    # from the parent's private surface AND from `ocx env --self`.
    insp_private_keys = {entry["key"] for entry in surface["private"]["env"]}
    env_self_keys = {entry["key"] for entry in env_self["items"]}
    assert "LEAF_B_SECRET" not in insp_private_keys, insp_private_keys
    assert "LEAF_B_SECRET" not in env_self_keys, env_self_keys

    # S-010 / C-016: the same oracle for `integrations` — app and leaf_a
    # each declare one namespace (leaf_a is admitted via TWO paths: public
    # from app directly, and interface through mid, so this also proves
    # cross-root/cross-path dedup on the integrations carrier). Compared
    # by the (namespace, package) SET, never the payload — the closure
    # carries no payload (C-016).
    # D16: the closure row spells the key `namespace`, the same word the flat
    # env envelope uses. Asserted on the raw row before the oracle compares
    # them: the helper below would raise `KeyError` on a regression to `name`,
    # but a crash names the line, not the contract.
    for row in surface["interface"]["integrations"]:
        assert "namespace" in row, f"D16: the closure integrations key is `namespace`, got {row}"
        assert "name" not in row, f"D16: `name` is the binaries/entrypoints spelling, got {row}"
        assert "value" not in row, f"C-016: the closure envelope is payload-free, got {row}"

    insp_iface_integrations = _integrations_by_digest(surface["interface"]["integrations"])
    env_consumer_integrations = _integrations_by_digest(env_consumer["integrations"])
    assert insp_iface_integrations == env_consumer_integrations
    # Non-empty on purpose: an equality between two EMPTY lists would pass
    # under an implementation that never populates the array at all — see
    # subsystem-tests.md "Unfalsifiable Greens".
    assert insp_iface_integrations, (
        "the interface surface must actually carry the declared namespaces, "
        "not merely agree with env on being empty"
    )
    assert {namespace for namespace, _ in insp_iface_integrations} == {
        "com.example.app", "com.example.leafa",
    }, insp_iface_integrations

    insp_private_integrations = _integrations_by_digest(surface["private"]["integrations"])
    env_self_integrations = _integrations_by_digest(env_self["integrations"])
    assert insp_private_integrations == env_self_integrations == [], (
        f"D4: --self / the private surface must carry ZERO integrations, "
        f"even though the interface surface (asserted above) is non-empty; "
        f"insp={insp_private_integrations} env_self={env_self_integrations}"
    )


def test_inspect_closure_entrypoint_conflict_reports_payload_and_exits_65(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """An unrealizable surface is reported in full AND exits 65.

    Two public deps claim the same entrypoint name, which
    ``composer::check_entrypoints`` hard-rejects at install/compose time with
    ``EntrypointCollision`` -> ``DataError``. ``inspect --closure`` sees the same
    condition without installing, so it exits with the same code — while still
    emitting the populated ``closure.conflicts.entrypoints`` a caller needs to
    act on. Payload and exit code are asserted together on purpose: either one
    alone would pass if the other regressed.
    """
    first = make_package_with_entrypoints(
        ocx, f"{unique_repo}_ep_a", tmp_path, entrypoints=["clash"], tag="1.0.0",
    )
    second = make_package_with_entrypoints(
        ocx, f"{unique_repo}_ep_b", tmp_path, entrypoints=["clash"], tag="1.0.0",
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],
        dependencies=[
            _dep_entry(ocx, first, visibility="public"),
            _dep_entry(ocx, second, visibility="public"),
        ],
    )

    import json as _json

    result = ocx.run("package", "inspect", "--closure", root.short, check=False)

    assert result.returncode == 65, (
        f"an unrealizable surface must exit 65 (DataError), got {result.returncode}\n"
        f"stderr: {result.stderr}"
    )

    data = inspect_entry(_json.loads(result.stdout), root.short)
    conflicts = data["closure"]["conflicts"]["entrypoints"]
    assert conflicts, "the conflict must still be reported in the payload, not just via the exit code"
    assert conflicts[0]["name"] == "clash"
    assert len(conflicts[0]["packages"]) == 2, conflicts


def test_inspect_closure_without_conflicts_exits_zero(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The green half of the exit-code contract: a realizable surface stays 0.

    Pairs with the 65 case above so neither outcome is the only one ever
    observed — a check that can only go one way is not a check.
    """
    dep = make_package_with_entrypoints(
        ocx, f"{unique_repo}_ep_solo", tmp_path, entrypoints=["solo"], tag="1.0.0",
    )
    root = make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        binaries=[],
        dependencies=[_dep_entry(ocx, dep, visibility="public")],
    )

    import json as _json

    result = ocx.run("package", "inspect", "--closure", root.short, check=False)

    assert result.returncode == 0, f"a realizable surface must exit 0\nstderr: {result.stderr}"
    data = inspect_entry(_json.loads(result.stdout), root.short)
    assert data["closure"]["conflicts"] == {"entrypoints": [], "repositories": []}


def test_inspect_closure_surface_env_rows_carry_the_authors_text(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Each closure-surface env row carries ``value``, the author's
    text before interpolation, beside ``key``, ``kind`` and ``package``."""
    root = make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path,
        env=[
            {"key": "PATH", "type": "path", "value": "${installPath}/bin", "visibility": "public"},
            {
                "key": "TOOL_DATA",
                "type": "constant",
                "value": "${installPath}/share/data",
                "visibility": "public",
            },
        ],
    )

    data = inspect_entry(
        ocx.json("package", "inspect", "--closure", root.short), root.short
    )

    rows = data["closure"]["surface"]["interface"]["env"]
    by_key = {row["key"]: row for row in rows}
    assert set(by_key) >= {"PATH", "TOOL_DATA"}, rows
    assert by_key["PATH"]["value"] == "${installPath}/bin", rows
    assert by_key["TOOL_DATA"]["value"] == "${installPath}/share/data", rows
    assert by_key["TOOL_DATA"]["kind"] == "constant", rows
    assert all(row["package"] for row in rows), rows
