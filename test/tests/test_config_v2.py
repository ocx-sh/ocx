# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `config.v2` chains: push, resolution, rolling tags, `config why`, `config test`.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` (7.1, 7.2, 7.7, 7.9,
7.10.1, 7.14, 15.1 to 15.3).

Written ahead of the implementation: every assertion follows the ADR, never
what a binary happens to print. Exit codes and slugs are the ADR 9.7 table;
report fields are the ADR 7.14 shapes.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from src import chains, documents
from src import forward_proxy as forward_proxy_mod
from src.helpers import make_package
from src.registry import (
    delete_manifest,
    fetch_manifest_digest,
    fetch_manifest_from_registry,
)
from src.runner import OcxRunner

pytestmark = pytest.mark.command(
    "config_why", "config_push", "config_test", "config_update"
)


# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


class Lines:
    """Named repositories under one unique prefix; pushes and reads documents of them."""

    def __init__(self, ocx: OcxRunner, prefix: str, tmp_path: Path) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.dir = tmp_path / "push"
        self.dir.mkdir()

    def repo(self, name: str) -> str:
        return f"{self.prefix}_{name}"

    def ref(self, name: str, tag: str = "1.0.0") -> str:
        return f"{self.ocx.registry}/{self.repo(name)}:{tag}"

    def push(
        self,
        name: str,
        tag: str,
        toml: str = "",
        *,
        cascade: bool = False,
        check: bool = True,
    ):
        return documents.push_config_v2(
            self.ocx, self.ref(name, tag), toml, self.dir, cascade=cascade, check=check
        )

    def push_json(
        self, name: str, tag: str, toml: str = "", *, cascade: bool = False
    ) -> dict:
        return json.loads(self.push(name, tag, toml, cascade=cascade).stdout)

    def raw(
        self, name: str, tag: str, toml: str, *, version: str | None = None, **kwargs
    ) -> str:
        """Write a document under `tag` bypassing the writer (re-pointing a tag, an unresolvable base)."""
        return documents.push_raw_document(
            self.ocx.registry, self.repo(name), toml, tag=tag, version=version, **kwargs
        )

    def digest(self, name: str, tag: str) -> str:
        return fetch_manifest_digest(self.ocx.registry, self.repo(name), tag)

    def has_tag(self, name: str, tag: str) -> bool:
        try:
            fetch_manifest_digest(self.ocx.registry, self.repo(name), tag)
        except RuntimeError:
            return False
        return True


def extends(*refs: str) -> str:
    return f"extends = {json.dumps(list(refs))}\n"


def facts(**values: str) -> str:
    return chains.toml_facts(values)


def error_of(result) -> dict:
    """The error document of a failed `--format json` run (stdout)."""
    return json.loads(result.stdout)["error"]


def assert_check_error(result, exit_code: int, kind: str, detail: str) -> None:
    """A `--check` that could not be made fails like the plain run: one error document, nothing else."""
    assert result.returncode == exit_code, result.stderr
    document = json.loads(result.stdout)
    assert "status" not in document, document
    assert document["exit_code"] == exit_code, document
    assert document["error"]["kind"] == kind, document
    assert document["error"]["detail"] == detail, document


def seed(ocx: OcxRunner, reference: str) -> None:
    chains.seed_managed(ocx, reference)


def update(
    ocx: OcxRunner,
    *args: str,
    check: bool = True,
    env_overrides: dict[str, str] | None = None,
):
    return ocx.run("config", "update", *args, check=check, env_overrides=env_overrides)


def update_json(ocx: OcxRunner, *args: str, exit_code: int) -> dict:
    # A `--check` that finds work exits 88 and still prints the report; every caller names its code.
    result = update(ocx, *args, check=False)
    assert result.returncode == exit_code, result.stderr
    return json.loads(result.stdout)


def why(ocx: OcxRunner, *args: str) -> dict:
    return ocx.json("config", "why", *args)


def repo_key(reference: str) -> str:
    """`registry/repository` of a reference (tag and digest removed)."""
    base = reference.split("@")[0]
    if ":" in base.rsplit("/", 1)[-1]:
        base = base.rsplit(":", 1)[0]
    return base


def layer_of(report: dict, ocx: OcxRunner, repo: str) -> dict:
    wanted = f"{ocx.registry}/{repo}"
    for layer in report["config_layers"]:
        if repo_key(layer["reference"]) == wanted:
            return layer
    raise AssertionError(
        f"no config layer for {wanted} in {[l['reference'] for l in report['config_layers']]}"
    )


def layer_repos(report: dict, ocx: OcxRunner) -> list[str]:
    prefix = f"{ocx.registry}/"
    return [
        repo_key(l["reference"]).removeprefix(prefix) for l in report["config_layers"]
    ]


def fact_of(report: dict, name: str) -> dict:
    return next(f for f in report["facts"] if f["name"] == name)


@pytest.fixture()
def lines(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> Lines:
    return Lines(ocx, unique_repo, tmp_path)


# ---------------------------------------------------------------------------
# push (ADR 7.1, 7.10.1)
# ---------------------------------------------------------------------------


def test_config_push_default_is_config_v2(lines: Lines, ocx: OcxRunner) -> None:
    report = lines.push_json("org", "1.0.0", facts(site="ber"), cascade=True)

    assert report["kind"] == "config_v2"
    assert set(report["tags_written"]) >= {"1.0.0", "1.0", "1", "latest"}
    manifest = fetch_manifest_from_registry(ocx.registry, lines.repo("org"), "1.0.0")
    assert manifest["artifactType"] == documents.CONFIG_V2_TYPE
    assert manifest["config"]["mediaType"] == documents.CONFIG_V2_MEDIA
    assert manifest["layers"] == []
    assert manifest["annotations"][documents.VERSION_ANNOTATION] == "1.0.0"


def test_config_v2_three_level_push_writes_rolling_tags_per_document(
    lines: Lines,
) -> None:
    org = lines.push_json("org", "1.0.0", facts(region="eu"), cascade=True)
    unit = lines.push_json(
        "unit", "2.1.0", extends(lines.ref("org", "1")), cascade=True
    )
    leaf = lines.push_json(
        "leaf", "1.4.2", extends(lines.ref("unit", "2")), cascade=True
    )

    assert {r["kind"] for r in (org, unit, leaf)} == {"config_v2"}
    assert set(unit["tags_written"]) >= {"2.1.0", "2.1", "2", "latest"}
    assert set(leaf["tags_written"]) >= {"1.4.2", "1.4", "1", "latest"}


def test_config_push_non_version_tag_with_cascade_refused(lines: Lines) -> None:
    result = lines.push("org", "stable", "", cascade=True, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "version_invalid"
    assert not lines.has_tag("org", "stable"), (
        "the cascade check runs before anything is uploaded"
    )


def test_config_push_non_version_tag_without_cascade_writes_no_version_annotation(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "stable", "")

    manifest = fetch_manifest_from_registry(ocx.registry, lines.repo("org"), "stable")
    assert documents.VERSION_ANNOTATION not in (manifest.get("annotations") or {})


def test_config_push_ocx_prefixed_tag_refused(lines: Lines) -> None:
    result = lines.push("org", "__ocx.config", "", check=False)

    assert result.returncode == 64
    assert error_of(result)["detail"] == "document_push_tag_invalid"
    assert not lines.has_tag("org", "__ocx.config")


def test_config_push_refuses_tag_holding_a_package(
    lines: Lines, ocx: OcxRunner, tmp_path: Path
) -> None:
    make_package(ocx, lines.repo("org"), "1.0.0", tmp_path, cascade=False)
    before = lines.digest("org", "1.0.0")

    result = lines.push("org", "1.0.0", facts(site="ber"), check=False)

    assert result.returncode == 81
    assert error_of(result)["detail"] == "document_push_tag_kind_conflict"
    assert lines.digest("org", "1.0.0") == before, (
        "the package under the tag is untouched"
    )


def test_config_push_kind_guard_refuses_legacy_tag(
    lines: Lines, ocx: OcxRunner
) -> None:
    chains.push_legacy_line(ocx, lines.ref("org", "1.0.0"), lines.dir)
    before = lines.digest("org", "1.0.0")

    result = lines.push("org", "1.0.0", facts(site="ber"), check=False)

    assert result.returncode == 81
    error = error_of(result)
    assert error["detail"] == "document_push_tag_kind_conflict"
    assert "--legacy-package" in error["message"], (
        "the refusal names the flag that fits the line"
    )
    assert lines.digest("org", "1.0.0") == before


def test_config_push_legacy_package_refuses_a_tag_holding_a_document(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    before = lines.digest("org", "1.0.0")

    result = chains.push_legacy_line(
        ocx, lines.ref("org", "1.0.0"), lines.dir, check=False
    )

    assert result.returncode == 81
    assert error_of(result)["detail"] == "document_push_tag_kind_conflict"
    assert lines.digest("org", "1.0.0") == before


@pytest.mark.parametrize("layers", ["none", "empty"])
def test_zero_layer_and_empty_descriptor_documents_both_read(
    lines: Lines, ocx: OcxRunner, layers: str
) -> None:
    lines.raw("org", "1.0.0", facts(site="ber"), version="1.0.0", layers=layers)
    seed(ocx, lines.ref("org", "1.0.0"))

    assert update(ocx).returncode == 0

    report = why(ocx)
    assert report["source_kind"] == "chain"
    assert (
        fact_of(report, "site")["set_by"]
        == layer_of(report, ocx, lines.repo("org"))["reference"]
    )


# ---------------------------------------------------------------------------
# Chain resolution (ADR 7.7, 15.1)
# ---------------------------------------------------------------------------


def test_config_v2_transitive_three_levels_resolves_on_host(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(region="eu"))
    lines.push("unit", "1.0.0", extends(lines.ref("org")) + facts(site="ber"))
    lines.push("leaf", "1.0.0", extends(lines.ref("unit")) + facts(team="pay"))
    seed(ocx, lines.ref("leaf"))

    update(ocx)
    report = why(ocx)

    assert report["source_kind"] == "chain"
    assert layer_repos(report, ocx) == [
        lines.repo("org"),
        lines.repo("unit"),
        lines.repo("leaf"),
    ], "bases load first"
    assert (
        fact_of(report, "region")["set_by"]
        == layer_of(report, ocx, lines.repo("org"))["reference"]
    )
    assert (
        fact_of(report, "site")["set_by"]
        == layer_of(report, ocx, lines.repo("unit"))["reference"]
    )
    assert (
        fact_of(report, "team")["set_by"]
        == layer_of(report, ocx, lines.repo("leaf"))["reference"]
    )


def test_config_v2_diamond_same_version_loads_once(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("base", "1.0.0", facts(region="eu"))
    lines.push("left", "1.0.0", extends(lines.ref("base")))
    # Distinct bytes: identity is the digest, so an identical `right` would be the same source as `left`.
    lines.push("right", "1.0.0", extends(lines.ref("base")) + facts(side="right"))
    lines.push("leaf", "1.0.0", extends(lines.ref("left"), lines.ref("right")))
    seed(ocx, lines.ref("leaf"))

    update(ocx)
    report = why(ocx)

    assert layer_repos(report, ocx) == [
        lines.repo(n) for n in ("base", "left", "right", "leaf")
    ]
    shared = [
        d
        for d in report["deduplicated_repositories"]
        if repo_key(d["repository"]).endswith(lines.repo("base"))
    ]
    assert len(shared) == 1 and len(shared[0]["paths"]) == 2, (
        "the base is reached by both paths, loaded once"
    )


def _counted_update(ocx: OcxRunner, proxy) -> tuple[int, int]:
    """Run `config update` through the counting proxy; returns the `(manifest, blob)` requests it sent."""
    proxy.requests.clear()
    ocx.env["OCX_INSECURE_REGISTRIES"] = ocx.registry
    ocx.run(
        "config",
        "update",
        env_overrides={
            "HTTP_PROXY": proxy.url,
            "HTTPS_PROXY": proxy.url,
            "NO_PROXY": "",
        },
    )
    manifests, blobs = proxy.registry_calls()
    return len(manifests), len(blobs)


def test_config_update_fetches_each_document_once_and_reads_stored_blobs_when_warm(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(region="eu"))
    lines.push("unit", "1.0.0", extends(lines.ref("org")) + facts(site="ber"))
    lines.push("leaf", "1.0.0", extends(lines.ref("unit")) + facts(team="pay"))
    seed(ocx, lines.ref("leaf"))

    with forward_proxy_mod.running({}) as proxy:
        cold = _counted_update(ocx, proxy)
        warm = _counted_update(ocx, proxy)

    assert cold == (3, 3), (
        "cold: a manifest and a blob per document of the 3-document chain, 2N requests"
    )
    assert warm == (3, 0), (
        "warm: the manifests only; the stored blobs are read from the store (ADR 7.9)"
    )


def _diamond_with_two_base_versions(lines: Lines) -> None:
    lines.push("base", "1.0.0", facts(region="eu"))
    lines.push("base", "2.0.0", facts(region="us"))
    lines.push("left", "1.0.0", extends(lines.ref("base", "1.0.0")))
    lines.push("right", "1.0.0", extends(lines.ref("base", "2.0.0")))


def test_config_v2_diamond_mismatch_refused_at_push_and_update_keeps_chain(
    lines: Lines, ocx: OcxRunner
) -> None:
    # Refused at push, naming both paths and the fix site.
    _diamond_with_two_base_versions(lines)
    refused = lines.push(
        "leaf", "1.0.0", extends(lines.ref("left"), lines.ref("right")), check=False
    )

    assert refused.returncode == 65
    error = error_of(refused)
    assert error["detail"] == "config_chain_conflict"
    for name in ("left", "right", "base"):
        assert lines.repo(name) in error["message"], f"the refusal names {name}"
    assert lines.repo("leaf") in error["message"], (
        "the nearest common ancestor is the fix site"
    )
    assert not lines.has_tag("leaf", "1.0.0")

    # Refused at refresh: the previous chain stays whole.
    lines.push("a", "1.0.0", facts(region="eu"))
    # b and c must differ: a registry serving one manifest under two repositories is refused.
    lines.push("b", "1.0.0", extends(lines.ref("a", "1.0.0")) + facts(side="b"))
    lines.push(
        "c", "1.0.0", extends(lines.ref("a", "1.0.0")) + facts(side="c"), cascade=True
    )
    lines.push("root", "1.0.0", extends(lines.ref("b"), lines.ref("c", "1")))
    seed(ocx, lines.ref("root"))
    update(ocx)
    before = why(ocx)

    lines.push("a", "2.0.0", facts(region="us"))
    lines.push(
        "c", "1.1.0", extends(lines.ref("a", "2.0.0")) + facts(side="c"), cascade=True
    )
    result = update(ocx, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_chain_conflict"
    assert why(ocx)["config_layers"] == before["config_layers"], (
        "a refused refresh leaves the chain untouched"
    )


def test_config_v2_common_parent_override_settles_conflict(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("d", "1.0.0", facts(region="x"))
    lines.push("d", "2.0.0", facts(region="y"))
    old, new = lines.digest("d", "1.0.0"), lines.digest("d", "2.0.0")
    # `a` pins `d` by digest: a replaced tag entry is never fetched, so only a digest names what it replaced.
    lines.push("a", "1.0.0", extends(f"{ocx.registry}/{lines.repo('d')}@{old}"))
    lines.push("c", "1.0.0", extends(lines.ref("d", "2.0.0")))
    lines.push(
        "e", "1.0.0", extends(lines.ref("a"), lines.ref("c"), lines.ref("d", "2.0.0"))
    )
    seed(ocx, lines.ref("e"))

    update(ocx)
    report = why(ocx)

    assert layer_of(report, ocx, lines.repo("d"))["manifest_digest"] == new, (
        "d resolves to the named version below e"
    )
    assert old not in [l["manifest_digest"] for l in report["config_layers"]]
    pin = next(
        p for p in report["pins"] if repo_key(p["repository"]).endswith(lines.repo("d"))
    )
    assert pin["replaced_digest"] == old
    assert lines.repo("e") in pin["pinned_by"]
    assert lines.repo("a") in pin["replaced_in"]


def test_config_why_pin_of_a_tag_entry_reports_the_replaced_digest(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("d", "1.0.0", facts(region="x"))
    lines.push("d", "2.0.0", facts(region="y"))
    old = lines.digest("d", "1.0.0")
    lines.push("a", "1.0.0", extends(lines.ref("d", "1.0.0")))
    lines.push("c", "1.0.0", extends(lines.ref("d", "2.0.0")))
    lines.push(
        "e", "1.0.0", extends(lines.ref("a"), lines.ref("c"), lines.ref("d", "2.0.0"))
    )
    seed(ocx, lines.ref("e"))

    update(ocx)
    pin = why(ocx)["pins"][0]

    assert pin["replaced_digest"] == old, (
        "the tag entry's digest is resolved, not left empty"
    )
    assert lines.repo("a") in pin["replaced_in"]


def test_config_why_pins_and_deduplicated_name_the_bare_repository(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("d", "1.0.0", facts(region="x"))
    lines.push("d", "2.0.0", facts(region="y"))
    old, new = lines.digest("d", "1.0.0"), lines.digest("d", "2.0.0")
    lines.push("a", "1.0.0", extends(lines.ref("d", "1.0.0")))
    lines.push("c", "1.0.0", extends(lines.ref("d", "2.0.0")))
    lines.push(
        "e",
        "1.0.0",
        extends(
            lines.ref("a"), lines.ref("c"), f"{ocx.registry}/{lines.repo('d')}@{new}"
        ),
    )
    seed(ocx, lines.ref("e"))

    update(ocx)
    report = why(ocx)

    bare = f"{ocx.registry}/{lines.repo('d')}"
    assert [p["repository"] for p in report["pins"]] == [bare]
    assert report["pins"][0]["replaced_digest"] == old
    assert all("@" not in d["repository"] for d in report["deduplicated_repositories"])


def test_config_v2_override_reaches_three_levels_below(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("d", "1.0.0", facts(region="x"))
    lines.push("d", "2.0.0", facts(region="y"))
    new = lines.digest("d", "2.0.0")
    lines.push("c", "1.0.0", extends(lines.ref("d", "1.0.0")))
    lines.push("b", "1.0.0", extends(lines.ref("c")))
    lines.push("a", "1.0.0", extends(lines.ref("b")))
    lines.push("e", "1.0.0", extends(lines.ref("a"), lines.ref("d", "2.0.0")))
    seed(ocx, lines.ref("e"))

    update(ocx)
    report = why(ocx)

    assert layer_of(report, ocx, lines.repo("d"))["manifest_digest"] == new
    assert fact_of(report, "region")["value"].strip('"') == "y"


def test_config_v2_pin_reaching_one_conflicting_path_still_refused(
    lines: Lines,
) -> None:
    # e -> [a, c]; a -> [b, d:2 (pin)]; b -> d:1; c -> d:3. The pin covers a's subtree only.
    for version in ("1.0.0", "2.0.0", "3.0.0"):
        lines.push("d", version, facts(region=version))
    lines.push("b", "1.0.0", extends(lines.ref("d", "1.0.0")))
    lines.push("a", "1.0.0", extends(lines.ref("b"), lines.ref("d", "2.0.0")))
    lines.push("c", "1.0.0", extends(lines.ref("d", "3.0.0")))

    result = lines.push(
        "e", "1.0.0", extends(lines.ref("a"), lines.ref("c")), check=False
    )

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_chain_conflict"
    assert not lines.has_tag("e", "1.0.0")


def test_config_v2_cycle_refused_at_push(lines: Lines) -> None:
    lines.push("a", "1.0.0", "")
    lines.push("b", "1.0.0", extends(lines.ref("a", "1.0.0")))

    # a:2 extending b closes the loop a:2 -> b -> a:1 (a repository already on the path is a cycle).
    result = lines.push("a", "2.0.0", extends(lines.ref("b")), check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_chain_conflict"
    assert not lines.has_tag("a", "2.0.0")


def test_config_v2_sixty_five_documents_refused(lines: Lines, ocx: OcxRunner) -> None:
    graph = {f"n{i}": ([f"n{i - 1}"] if i else []) for i in range(64)}
    chain = chains.build_chain(ocx, lines.prefix, graph, lines.dir / "ladder")
    assert len(chain.references) == 64, "64 documents are within the cap"

    result = lines.push("n64", "1.0.0", extends(chain.ref("n63")), check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_chain_conflict"
    assert not lines.has_tag("n64", "1.0.0")


# ---------------------------------------------------------------------------
# Rolling tags and cascade (ADR 7.9, 12.3, 15.2)
# ---------------------------------------------------------------------------


def test_config_v2_rolling_tag_moves_and_host_follows(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1.0.0", facts(site="ber"), cascade=True)
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    assert layer_of(why(ocx), ocx, lines.repo("leaf"))[
        "manifest_digest"
    ] == lines.digest("leaf", "1.0.0")

    lines.push("leaf", "1.1.0", facts(site="muc"), cascade=True)
    moved = update_json(ocx, exit_code=0)

    layer = layer_of(moved, ocx, lines.repo("leaf"))
    assert layer["status"] == "moved"
    assert layer["version"] == "1.1.0" and layer["previous_version"] == "1.0.0"
    assert layer["manifest_digest"] == lines.digest("leaf", "1.1.0")
    assert fact_of(why(ocx), "site")["value"].strip('"') == "muc"


def test_config_v2_base_tag_moves_without_leaf_push(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"), cascade=True)
    lines.push("leaf", "1.0.0", extends(lines.ref("org", "1")))
    seed(ocx, lines.ref("leaf"))
    update(ocx)

    lines.push("org", "1.1.0", facts(site="muc"), cascade=True)
    moved = update_json(ocx, exit_code=0)

    assert layer_of(moved, ocx, lines.repo("org"))["status"] == "moved"
    assert layer_of(moved, ocx, lines.repo("leaf"))["status"] == "unchanged", (
        "the leaf was never pushed again"
    )
    report = why(ocx)
    assert layer_of(report, ocx, lines.repo("org"))["manifest_digest"] == lines.digest(
        "org", "1.1.0"
    )
    assert fact_of(report, "site")["value"].strip('"') == "muc"


def test_config_v2_base_tag_moved_down_is_followed_with_warning(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    lines.push("org", "1.1.0", facts(site="muc"), cascade=True)
    lines.push("leaf", "1.0.0", extends(lines.ref("org", "1")))
    seed(ocx, lines.ref("leaf"))
    update(ocx)

    # The admin re-points the rolling tag to the older document on purpose (nothing is refused).
    older = lines.raw("org", "1", facts(site="ber"), version="1.0.0")
    result = update(ocx)

    assert "moved from 1.1.0 to 1.0.0" in result.stderr
    report = json.loads(result.stdout)
    layer = layer_of(report, ocx, lines.repo("org"))
    assert layer["manifest_digest"] == older
    assert layer["version"] == "1.0.0" and layer["previous_version"] == "1.1.0"


def test_config_v2_root_pinned_with_update_version(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1.0.0", facts(site="ber"), cascade=True)
    lines.push("leaf", "1.1.0", facts(site="muc"), cascade=True)
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    assert layer_of(why(ocx), ocx, lines.repo("leaf"))["version"] == "1.1.0"

    update(ocx, "1.0.0")  # an older version on purpose

    layer = layer_of(why(ocx), ocx, lines.repo("leaf"))
    assert layer["version"] == "1.0.0"
    assert layer["manifest_digest"] == lines.digest("leaf", "1.0.0")

    update(ocx)  # ADR 7.9: the next plain update follows the root's tag again

    assert layer_of(why(ocx), ocx, lines.repo("leaf"))["version"] == "1.1.0"


def test_refresh_seeing_two_tags_of_one_repository_at_different_digests_keeps_previous_chain(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("base", "1.0.0", facts(site="ber"), cascade=True)
    lines.push("a", "1.0.0", extends(lines.ref("base", "1")))
    lines.push("b", "1.0.0", extends(lines.ref("base", "latest")))
    lines.push("leaf", "1.0.0", extends(lines.ref("a"), lines.ref("b")))
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    before = why(ocx)

    # A cascade push half-way through: `latest` already moved, `1` has not.
    lines.raw("base", "latest", facts(site="muc"), version="1.1.0")
    result = update(ocx, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_chain_conflict"
    assert why(ocx)["config_layers"] == before["config_layers"]

    lines.raw("base", "1", facts(site="muc"), version="1.1.0")  # the push finishes
    assert update(ocx, check=False).returncode == 0, "the next refresh succeeds"


def test_config_v2_minor_rolling_tag_stages_base_change(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.2.0", facts(site="ber"), cascade=True)
    lines.push("leaf", "1.0.0", extends(lines.ref("org", "1.2")))
    seed(ocx, lines.ref("leaf"))
    update(ocx)

    lines.push("org", "1.2.1", facts(site="ber2"), cascade=True)
    patch = update_json(ocx, exit_code=0)
    assert layer_of(patch, ocx, lines.repo("org"))["version"] == "1.2.1", (
        "a patch release moves the minor tag"
    )

    lines.push("org", "1.3.0", facts(site="muc"), cascade=True)
    staged = update_json(ocx, exit_code=0)

    layer = layer_of(staged, ocx, lines.repo("org"))
    assert layer["version"] == "1.2.1" and layer["status"] == "unchanged", (
        "the next minor is staged, not followed"
    )
    lines.push(
        "leaf", "1.1.0", extends(lines.ref("org", "1.3"))
    )  # the admin opts the ring in
    update(ocx, "1.1.0")
    assert layer_of(why(ocx), ocx, lines.repo("org"))["version"] == "1.3.0"


def test_config_v2_ring_leaf_extends_base_by_digest(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"), cascade=True)
    pinned = lines.digest("org", "1.0.0")
    lines.push("ring", "1.0.0", extends(f"{ocx.registry}/{lines.repo('org')}@{pinned}"))
    seed(ocx, lines.ref("ring"))
    update(ocx)

    lines.push("org", "1.1.0", facts(site="muc"), cascade=True)
    update(ocx)

    report = why(ocx)
    assert layer_of(report, ocx, lines.repo("org"))["manifest_digest"] == pinned, (
        "a digest never moves"
    )
    assert fact_of(report, "site")["value"].strip('"') == "ber"


def test_config_v2_absent_base_tag_exits_79_and_keeps_chain(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"), cascade=True)
    lines.push("leaf", "1.0.0", extends(lines.ref("org", "1")), cascade=True)
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    before = why(ocx)

    # A leaf whose base tag the registry does not serve (the writer would refuse it; push by hand).
    lines.raw("leaf", "1", extends(lines.ref("org", "9.9.9")), version="1.0.1")
    result = update(ocx, check=False)

    assert result.returncode == 79
    assert error_of(result)["detail"] == "document_not_found"
    assert why(ocx)["config_layers"] == before["config_layers"]


def test_config_v2_unreachable_base_exits_75_and_keeps_chain(
    lines: Lines, ocx: OcxRunner
) -> None:
    """A base on a registry that refuses the connection is unavailable (75), never absent (79)."""
    lines.push("org", "1.0.0", facts(site="ber"), cascade=True)
    lines.push("leaf", "1.0.0", extends(lines.ref("org", "1")), cascade=True)
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    before = why(ocx)

    # Port 1 refuses connections; the leaf itself stays reachable, so only its base is down.
    lines.raw("leaf", "1", extends("localhost:1/down/base:1"), version="1.0.1")
    result = update(ocx, check=False)

    assert result.returncode == 75, result.stderr
    assert why(ocx)["config_layers"] == before["config_layers"], (
        "the stored chain is untouched"
    )


def test_update_check_fails_like_the_plain_run_for_a_deleted_base(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"), cascade=True)
    lines.push("leaf", "1.0.0", extends(lines.ref("org", "1")), cascade=True)
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    delete_manifest(ocx.registry, lines.repo("org"), lines.digest("org", "1"))

    assert_check_error(update(ocx, "--check", check=False), 79, "not_found", "document_not_found")
    assert update(ocx, check=False).returncode == 79


def test_update_check_offline_fails_with_the_offline_refusal(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("org", "1.0.0"))
    update(ocx)

    result = ocx.run("--offline", "config", "update", "--check", check=False)

    assert_check_error(result, 81, "permission_denied", "offline_mode")


def test_update_offline_fails_with_the_offline_refusal(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("org", "1.0.0"))
    update(ocx)

    result = ocx.run("--offline", "config", "update", check=False)

    assert_check_error(result, 81, "permission_denied", "offline_mode")


def test_update_check_exits_82_for_a_blocked_layer_beside_an_applicable_one(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("orga", "1", facts(site="ber"))
    lines.push("orgb", "1", facts(zone="eu"))
    lines.push("leaf", "1", extends(lines.ref("orga", "1"), lines.ref("orgb", "1")))
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    # One base moves to a document this ocx can apply; the other moves to one it refuses.
    lines.raw("orga", "1", facts(site="muc"), version="1")
    lines.raw("orgb", "1", 'requires = { ocx = ">=99.0.0" }\n' + facts(zone="us"), version="1")

    result = update(ocx, "--check", check=False)

    assert result.returncode == 82, result.stderr
    report = json.loads(result.stdout)
    assert "error" not in report, "the report is the one document"
    layers = {name: next(l for l in report["config_layers"] if l["reference"].endswith(f"{name}:1")) for name in ("orga", "orgb")}
    assert layers["orga"]["status"] == "moved" and not layers["orga"].get("message"), layers
    assert "99.0.0" in layers["orgb"]["message"], layers
    assert report["blocked"] is True


# ---------------------------------------------------------------------------
# ocx config why
# ---------------------------------------------------------------------------


def test_config_why_without_managed_configuration_reports_none(ocx: OcxRunner) -> None:
    report = why(ocx)

    assert report["source_kind"] == "none"
    assert report["config_layers"] == []


def test_config_why_names_layers_origins_and_shadowed_values(
    lines: Lines, ocx: OcxRunner
) -> None:
    org_default = '[registry]\ndefault = "org.example"\n'
    leaf_default = '[registry]\ndefault = "leaf.example"\n'
    lines.push("org", "1.0.0", org_default + facts(site="ber"))
    lines.push(
        "leaf", "1.0.0", extends(lines.ref("org")) + leaf_default + facts(site="muc")
    )
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    ocx.env.pop("OCX_DEFAULT_REGISTRY")  # an env override would shadow the layers

    report = why(ocx, "registry.default")
    # A KEY report names the key's origins only; the layer table is the unfiltered report's.
    whole = why(ocx)

    org_ref = layer_of(whole, ocx, lines.repo("org"))["reference"]
    leaf_ref = layer_of(whole, ocx, lines.repo("leaf"))["reference"]
    assert report["source_kind"] == "chain"
    assert report["seed"] == lines.ref("leaf") and report["root"].startswith(
        repo_key(leaf_ref)
    )
    key = next(k for k in report["keys"] if k["key"] == "registry.default")
    assert "leaf.example" in key["value"] and key["set_by"] == leaf_ref
    assert [(s["set_by"], "org.example" in s["value"]) for s in key["shadowed_values"]] == [
        (org_ref, True)
    ]
    assert fact_of(whole, "site")["set_by"] == leaf_ref


def test_config_why_host_local_fact_wins_over_chain_fact(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("org"))
    update(ocx)
    chains.write_facts(ocx, {"site": "local"})

    fact = fact_of(why(ocx), "site")

    assert "local" in fact["value"]
    assert repo_key(fact["set_by"]) != f"{ocx.registry}/{lines.repo('org')}", (
        "a host-local tier names the origin"
    )


def test_config_why_fact_overridden_in_a_leaf_lists_the_shadowed_value(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    lines.push("leaf", "1.0.0", extends(lines.ref("org")) + facts(site="muc"))
    seed(ocx, lines.ref("leaf"))
    update(ocx)

    fact = fact_of(why(ocx), "site")

    assert "muc" in fact["value"]
    assert [
        ("ber" in s["value"], lines.repo("org") in s["set_by"]) for s in fact["shadowed_values"]
    ] == [(True, True)]


_CREDENTIAL_URL = "https://user:tok3n@mirror.example/p?sig=abc123#frag9"


def test_config_why_never_prints_url_credentials_in_lists_or_facts(
    lines: Lines, ocx: OcxRunner
) -> None:
    """Userinfo, query and fragment of a URL leave every dump: list value, fact, shadowed fact."""
    lines.push(
        "org", "1.0.0", facts(endpoint=_CREDENTIAL_URL) + f'[custom]\nurls = ["{_CREDENTIAL_URL}"]\n'
    )
    lines.push("leaf", "1.0.0", extends(lines.ref("org")) + facts(endpoint=_CREDENTIAL_URL))
    seed(ocx, lines.ref("leaf"))
    update(ocx)

    plain = ocx.run("config", "why").stdout
    as_json = ocx.run("config", "why", "--format", "json").stdout
    for output in (plain, as_json):
        for secret in ("tok3n", "abc123", "frag9"):
            assert secret not in output, f"{secret} leaked:\n{output}"
        assert "mirror.example/p" in output, "the host and path stay in the dump"
    assert fact_of(json.loads(as_json), "endpoint")["shadowed_values"], "the shadowed fact must be listed"


def test_config_why_never_prints_a_url_credential_glued_to_punctuation(
    lines: Lines, ocx: OcxRunner
) -> None:
    """A URL inside prose, touching a bracket or a comma, loses its credentials too."""
    lines.push("org", "1.0.0", facts(endpoint=f"see ({_CREDENTIAL_URL}), then retry"))
    seed(ocx, lines.ref("org"))
    update(ocx)

    output = ocx.run("config", "why", "--format", "json").stdout

    for secret in ("tok3n", "abc123", "frag9"):
        assert secret not in output, f"{secret} leaked:\n{output}"
    assert "mirror.example/p" in output, "the host and path stay in the dump"


def test_config_why_never_prints_a_credential_behind_whitespace_inside_a_url(
    lines: Lines, ocx: OcxRunner
) -> None:
    """A space inside the query still parses as one URL, so its api key leaves the dump."""
    lines.push("org", "1.0.0", facts(endpoint="https://mirror.example/v1/logs?a=b c&api_key=SECRET8"))
    seed(ocx, lines.ref("org"))
    update(ocx)

    plain = ocx.run("config", "why").stdout
    as_json = ocx.run("config", "why", "--format", "json").stdout

    for output in (plain, as_json):
        assert "SECRET8" not in output, f"the api key leaked:\n{output}"
        assert "mirror.example/v1/logs" in output, f"the host and path stay:\n{output}"


def test_config_why_never_prints_a_url_nested_in_a_query_value(
    lines: Lines, ocx: OcxRunner
) -> None:
    """Nothing from a query leaves the dump, a URL inside it included."""
    nested = "https://collector/v1?forward=https://hooks.example/services/SECRETPATH"
    lines.push("org", "1.0.0", facts(endpoint=nested))
    seed(ocx, lines.ref("org"))
    update(ocx)

    plain = ocx.run("config", "why").stdout
    as_json = ocx.run("config", "why", "--format", "json").stdout

    for output in (plain, as_json):
        assert "SECRETPATH" not in output, f"the nested path leaked:\n{output}"
        assert "hooks.example" not in output, f"the nested host leaked:\n{output}"
        assert "collector/v1" in output, f"the host and path stay:\n{output}"


def test_config_why_never_prints_the_api_key_of_an_ipv6_telemetry_endpoint(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A bracketed host is legal in a URL; the query that carries the key still leaves the dump."""
    config = tmp_path / "telemetry.toml"
    config.write_text('[telemetry]\nendpoint = "https://[fd00::1]:4318/v1/logs?api_key=SECRET7"\n')
    env = {"OCX_CONFIG": str(config)}

    plain = ocx.run("config", "why", env_overrides=env).stdout
    as_json = ocx.run("config", "why", "--format", "json", env_overrides=env).stdout

    for output in (plain, as_json):
        assert "SECRET7" not in output, f"the api key leaked:\n{output}"
        assert "[fd00::1]:4318/v1/logs" in output, f"the endpoint host and path stay:\n{output}"


def test_config_why_never_prints_the_value_of_a_fact_named_like_a_secret(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A fact name that says token, password or secret masks its value the way a key does."""
    config = tmp_path / "facts.toml"
    config.write_text('[facts]\napi_token = "hunter2"\nsite = "lab"\n')
    env = {"OCX_CONFIG": str(config)}

    plain = ocx.run("config", "why", env_overrides=env).stdout
    as_json = ocx.run("config", "why", "--format", "json", env_overrides=env).stdout

    for output in (plain, as_json):
        assert "hunter2" not in output, f"the fact value leaked:\n{output}"
        assert "api_token" in output and "lab" in output, f"the other facts stay:\n{output}"


def test_config_why_lists_patch_sources_and_keeps_an_unsigned_base_policy(
    lines: Lines, ocx: OcxRunner
) -> None:
    source = f"{ocx.registry}/{lines.repo('rules')}:1"
    policy = (
        "[[trust.policy]]\n"
        f'scope = "{ocx.registry}/{lines.repo("pkgs")}"\n'
        'signers = [{ kind = "keyless", identity = "ci@corp.example", oidc_issuer = "https://token.corp.example" }]\n'
    )
    lines.push("org", "1.0.0", policy + chains.toml_sources([source]))
    lines.push("leaf", "1.0.0", extends(lines.ref("org")))
    seed(ocx, lines.ref("leaf"))
    update(ocx)

    report = why(ocx)

    org_ref = layer_of(report, ocx, lines.repo("org"))["reference"]
    assert [(p["source"], p["set_by"]) for p in report["patch_sources"]] == [
        (source, org_ref)
    ]
    assert report["dropped_policies"] == [], (
        "a document loads whole: an unsigned base loses nothing"
    )
    assert any(k["key"].startswith("trust.policy") for k in report["keys"]), (
        "the base's trust policy is an effective key"
    )


def test_config_why_unknown_key_is_an_empty_result_exit_zero(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("org"))
    update(ocx)

    result = ocx.run("config", "why", "no.such.key", check=False)

    assert result.returncode == 0
    assert json.loads(result.stdout)["keys"] == []


# ---------------------------------------------------------------------------
# ocx config test
# ---------------------------------------------------------------------------


def test_config_test_reports_chain_layers_of_a_v2_candidate(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(region="eu"))
    lines.push("unit", "1.0.0", extends(lines.ref("org")))
    candidate = documents.write_document(
        lines.dir, "candidate.toml", extends(lines.ref("unit")) + facts(team="pay")
    )

    report = ocx.json("config", "test", str(candidate))

    assert report["valid"] is True
    assert [
        (l["reference"], l["manifest_digest"]) for l in report["config_layers"]
    ] == [
        (lines.ref("org"), lines.digest("org", "1.0.0")),
        (lines.ref("unit"), lines.digest("unit", "1.0.0")),
    ], "bases first, each pinned to the digest it resolves to"
    assert report.get("ignored_keys", []) == []


def test_config_test_refuses_the_chain_conflict_push_refuses(
    lines: Lines, ocx: OcxRunner
) -> None:
    _diamond_with_two_base_versions(lines)
    candidate = documents.write_document(
        lines.dir, "leaf.toml", extends(lines.ref("left"), lines.ref("right"))
    )

    result = ocx.run("config", "test", str(candidate), check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_chain_conflict"
    assert "candidate.invalid" not in result.stdout, result.stdout
    assert "your draft" in error_of(result)["message"], result.stdout


def test_config_test_legacy_mode_refuses_header_keys(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", "")
    candidate = documents.write_document(
        lines.dir, "legacy.toml", extends(lines.ref("org"))
    )

    result = ocx.run("config", "test", "--legacy-package", str(candidate), check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "config_document_invalid"


def test_update_check_marks_a_moved_layer_that_needs_a_newer_ocx_blocked(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("org", "1.0.0"))
    update(ocx)
    lines.raw(
        "org",
        "1.0.0",
        'requires = { ocx = ">=99.0.0" }\n' + facts(site="muc"),
        version="1.0.0",
    )

    layer = update_json(ocx, "--check", exit_code=82)["config_layers"][0]

    assert layer["status"] == "moved"
    assert "99.0.0" in layer["message"]


# ---------------------------------------------------------------------------
# Plain output safety: remote- and config-controlled strings never reach the terminal raw
# ---------------------------------------------------------------------------

RLO = chr(0x202E)
HOSTILE_VERSION = "1\x1b]52;c;QUJD\x07\nFAKE" + RLO
HOSTILE_KEYS = (
    '[registries."a\\nFAKE ROW  true"]\n'
    "insecure = true\n"
    '[registries."loc\\u001b]8;;http://evil\\u0007al"]\n'
    '[mirrors."ev\\u001b[2Jil.example"]\n'
    '"unk\\u001b[1mown\\u0007" = 1\n'
)


def assert_plain_safe(text: str) -> None:
    for raw in ("\x1b", "\x07", RLO, "\x9b", "\x85"):
        assert raw not in text, f"raw {raw!r} reached plain output: {text!r}"
    assert not any(line.startswith("FAKE") for line in text.splitlines()), text


def test_config_why_plain_escapes_a_hostile_version_annotation(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.raw("org", "1.0.0", facts(region="eu"), version=HOSTILE_VERSION)
    seed(ocx, lines.ref("org"))
    update(ocx)

    out = ocx.plain("config", "why").stdout

    assert_plain_safe(out)
    assert "QUJD" in out, "the text stays visible, only the control bytes go"


def test_config_why_and_test_plain_escape_hostile_key_names(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.raw("org", "1.0.0", HOSTILE_KEYS)
    seed(ocx, lines.ref("org"))
    update(ocx)
    candidate = documents.write_document(lines.dir, "candidate.toml", HOSTILE_KEYS)

    assert_plain_safe(ocx.plain("config", "why").stdout)
    assert_plain_safe(ocx.plain("config", "test", str(candidate)).stdout)


@pytest.mark.parametrize("body", [b"registry = [\n", b"\xff\xfe"], ids=["toml", "utf8"])
@pytest.mark.parametrize("verb", ["test", "push"])
def test_config_document_that_is_not_utf8_toml_exits_65(
    lines: Lines, ocx: OcxRunner, body: bytes, verb: str
) -> None:
    """ADR 9.7: a candidate that is not UTF-8 TOML is `config_document_invalid`, never the legacy 78 slug."""
    candidate = lines.dir / "bad.toml"
    candidate.write_bytes(body)
    args = (
        ["config", "test", str(candidate)]
        if verb == "test"
        else [
            "config",
            "push",
            "--identifier",
            lines.ref("bad", "1.0.0"),
            str(candidate),
        ]
    )

    result = ocx.run(*args, check=False)

    assert result.returncode == 65, result.stderr
    assert error_of(result)["detail"] == "config_document_invalid"


@pytest.mark.parametrize("defect", ["oversize", "annotations"])
def test_seed_with_an_invalid_document_reports_the_document_refusal(
    lines: Lines, ocx: OcxRunner, defect: str
) -> None:
    """The refusal names the document's own defect, not the legacy fetch's missing tar+gzip layer."""
    if defect == "oversize":
        lines.raw("bad", "1.0.0", documents.oversize_config())
        expected = "document_too_large"
    elif defect == "annotations":
        lines.raw("bad", "1.0.0", "", annotations=documents.many_annotations(2000))
        expected = "document_too_large"
    seed(ocx, lines.ref("bad", "1.0.0"))

    result = update(ocx, check=False)

    assert result.returncode == 65, result.stderr
    assert "tar+gzip" not in result.stderr
    if expected:
        assert expected in result.stderr or expected in result.stdout


def test_update_resume_keeps_the_pause_when_the_sync_is_blocked(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("org", "1.0.0"))
    update(ocx)
    update(ocx, "--pause", "2d")
    lines.raw(
        "org",
        "1.0.0",
        'requires = { ocx = ">=99.0.0" }\n' + facts(site="muc"),
        version="1.0.0",
    )

    resumed = update(ocx, "--resume", check=False)

    assert resumed.returncode == 82
    assert "pause_ends_at" in json.dumps(update_json(ocx, "--check", exit_code=82))


def test_update_check_keeps_the_layers_when_a_moved_chain_is_blocked(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("orgb", "1", facts(site="ber"))
    lines.push("leaf", "1", extends(lines.ref("orgb", "1")))
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    lines.raw(
        "orgb",
        "1",
        'requires = { ocx = ">=99.0.0" }\n' + facts(site="muc"),
        version="1",
    )

    report = update_json(ocx, "--check", exit_code=82)

    assert report["drift"] is True
    assert report["blocked"] is True
    layer = next(
        l for l in report["config_layers"] if l["reference"].endswith("orgb:1")
    )
    assert "99.0.0" in layer["message"]


def test_update_check_marks_a_blocked_base_the_moved_leaf_now_extends(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1", facts(site="ber"))
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    lines.raw(
        "newbase",
        "1",
        'requires = { ocx = ">=99.0.0" }\n' + facts(site="muc"),
        version="1",
    )
    lines.raw("leaf", "1", extends(lines.ref("newbase", "1")), version="1")

    report = update_json(ocx, "--check", exit_code=82)

    assert report["drift"] is True
    assert any("99.0.0" in (l.get("message") or "") for l in report["config_layers"]), (
        report
    )


def test_update_check_fails_like_the_update_on_a_base_the_moved_leaf_now_extends_with_a_bad_header(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1", facts(site="ber"))
    seed(ocx, lines.ref("leaf", "1"))
    update(ocx)
    lines.raw("newbase", "1", 'extends = "not a list"\n', version="1")
    lines.raw("leaf", "1", extends(lines.ref("newbase", "1")), version="1")

    check = update(ocx, "--check", check=False)
    plain = update(ocx, check=False)

    assert plain.returncode == 65, plain.stderr
    assert check.returncode == plain.returncode, check.stderr
    assert error_of(check)["detail"] == error_of(plain)["detail"]


# ---------------------------------------------------------------------------
# Hosts that must stay recoverable, and byte-rewriting proxies (user wave 3)
# ---------------------------------------------------------------------------

_PLAIN_HTTP_MIRROR_PORT = "9"


def _mirror_doc(ocx: OcxRunner) -> str:
    """A layer whose mirror is plain HTTP on a host the invocation does not allow."""
    return (
        f'[mirrors]\n"{ocx.registry}" = "http://localhost:{_PLAIN_HTTP_MIRROR_PORT}"\n'
    )


def test_config_setup_refuses_a_chain_this_host_would_fail_to_load(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1.0.0", _mirror_doc(ocx))

    result = ocx.run(
        "config", "setup", "--managed-config", lines.ref("leaf"), check=False
    )

    assert result.returncode == 78, result.stderr
    message = error_of(result)["message"]
    assert lines.repo("leaf") in message and f"mirrors.{ocx.registry}" in message
    # Nothing was adopted: the host keeps working and has no chain.
    ocx.env.pop("OCX_MANAGED_CONFIG", None)
    assert ocx.run("config", "why", check=False).returncode == 0


def test_a_stored_chain_the_host_refuses_leaves_update_and_why_runnable(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1.0.0", _mirror_doc(ocx))
    seed(ocx, lines.ref("leaf"))
    allowed = {
        "OCX_INSECURE_REGISTRIES": f"{ocx.registry},localhost:{_PLAIN_HTTP_MIRROR_PORT}"
    }
    # The host-local allowance is what lets the chain be adopted; removing it later must not brick the host.
    update(ocx, env_overrides=allowed)

    why_result = ocx.run("config", "why", check=False)
    assert why_result.returncode == 0, why_result.stderr
    assert "run 'ocx config update'" in why_result.stderr

    # The fixed chain arrives through the chain itself.
    lines.push("leaf", "1.0.0", facts(site="ber"))
    fixed = update(ocx, check=False)
    assert fixed.returncode == 0, fixed.stderr
    assert fact_of(why(ocx), "site")


def test_a_document_blob_that_does_not_match_its_digest_exits_65_digest_mismatch(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("leaf", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("leaf"))
    through_proxy = {"NO_PROXY": ""}
    with forward_proxy_mod.running({}) as proxy:
        proxy.rewrite_blobs = lambda body: b"# rewritten in flight\n" + body
        through_proxy |= {"HTTP_PROXY": proxy.url, "HTTPS_PROXY": proxy.url}
        fresh = ocx.run(
            "config",
            "setup",
            "--managed-config",
            lines.ref("leaf"),
            check=False,
            env_overrides=through_proxy,
        )
        refresh = update(ocx, check=False, env_overrides=through_proxy)

    for result in (fresh, refresh):
        assert result.returncode == 65, result.stderr
        error = error_of(result)
        assert error["detail"] == "digest_mismatch"
        assert error["message"].count("Invalid digest") <= 1, (
            "the digest text is said once"
        )


def test_an_invalid_fact_name_warns_once_per_command(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    config = tmp_path / "facts.toml"
    config.write_text('[facts]\n"Bad-Name" = "x"\nsite = "lab"\n')

    result = ocx.run(
        "config", "why", check=False, env_overrides={"OCX_CONFIG": str(config)}
    )

    assert result.stderr.count("[facts] name `Bad-Name` is invalid") == 1, result.stderr


_FACT_WARNING = "[facts] name `Bad-Name` is invalid"


def _bad_fact_config(tmp_path: Path) -> dict[str, str]:
    config = tmp_path / "facts.toml"
    config.write_text('[facts]\n"Bad-Name" = "x"\nsite = "lab"\n')
    return {"OCX_CONFIG": str(config)}


@pytest.mark.parametrize(
    "argv",
    [
        pytest.param(["package", "env"], id="package_env"),
        pytest.param(["package", "exec"], id="package_exec"),
    ],
)
def test_a_config_warning_is_debug_on_an_environment_evaluation_command(
    ocx: OcxRunner, published_package, tmp_path: Path, argv: list[str]
) -> None:
    """Config-load warnings stay out of a command whose stderr feeds a shell or a tool.

    The positive control is the same config on `config why`, which still warns:
    without it a config that stopped warning would pass this test.
    """
    env = _bad_fact_config(tmp_path)
    tail = ["--", "true"] if argv[-1] == "exec" else []

    control = ocx.run("config", "why", check=False, env_overrides=env)
    assert _FACT_WARNING in control.stderr, control.stderr

    quiet = ocx.run(*argv, published_package.short, *tail, check=False, env_overrides=env)
    assert quiet.returncode == 0, quiet.stderr
    assert _FACT_WARNING not in quiet.stderr, quiet.stderr

    loud = ocx.run(
        "--log-level", "debug", *argv, published_package.short, *tail, check=False, env_overrides=env
    )
    assert _FACT_WARNING in loud.stderr, "--log-level debug still shows the warning"


def test_a_config_warning_is_debug_on_ocx_env_and_ocx_exec(
    ocx: OcxRunner, published_package, tmp_path: Path
) -> None:
    """The project-tier pair: `ocx env` and `ocx exec -- true` evaluate an environment too."""
    env = _bad_fact_config(tmp_path)
    project = tmp_path / "project"
    project.mkdir()
    (project / "ocx.toml").write_text(f'[tools]\ntool = "{ocx.registry}/{published_package.repo}:{published_package.tag}"\n')
    ocx.run("--project", str(project / "ocx.toml"), "lock", check=True)

    control = ocx.run("config", "why", check=False, env_overrides=env)
    assert _FACT_WARNING in control.stderr, control.stderr

    for argv in (["env"], ["exec", "--", "true"]):
        result = ocx.run("--project", str(project / "ocx.toml"), *argv, check=False, env_overrides=env)
        assert result.returncode == 0, result.stderr
        assert _FACT_WARNING not in result.stderr, (argv, result.stderr)


def _assert_required_tier_reported_unusable(ocx: OcxRunner) -> None:
    result = ocx.run("config", "why", check=False)
    assert result.returncode == 0, result.stderr
    assert "run 'ocx config update'" in result.stderr, result.stderr
    assert json.loads(result.stdout)["source_kind"] == "unusable", result.stdout

    checked = update(ocx, "--check", check=False)
    assert checked.returncode == 88, checked.stderr
    report = json.loads(checked.stdout)
    assert report["status"] == "would_update", report
    assert report["message"], report


@pytest.mark.parametrize("damage", ["deleted", "format_99"])
def test_config_why_and_check_say_so_when_a_required_chain_pointer_is_gone_or_unknown(
    lines: Lines, ocx: OcxRunner, damage: str
) -> None:
    lines.push("leaf", "1.0.0", facts(site="ber"))
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    pointer = ocx.ocx_home / "state" / "config-chain" / "current.toml"
    if damage == "deleted":
        pointer.unlink()
    else:
        text = pointer.read_text()
        damaged = text.replace("schema_version = 1", "schema_version = 99")
        assert damaged != text, "the pointer must carry `schema_version = 1` for the damage to land"
        pointer.write_text(damaged)

    _assert_required_tier_reported_unusable(ocx)


def _damage_chain_pointer(ocx: OcxRunner, damage: str) -> None:
    root = ocx.ocx_home / "state" / "config-chain"
    pointer = root / "current.toml"
    if damage == "deleted":
        pointer.unlink()
    elif damage == "format_99":
        pointer.write_text(pointer.read_text().replace("schema_version = 1", "schema_version = 99"))
    elif damage == "torn_pointer":
        pointer.write_text(pointer.read_text()[:12])
    else:
        min((root / "documents").glob("*.toml")).unlink()


@pytest.mark.parametrize("damage", ["deleted", "format_99", "torn_pointer", "missing_document"])
def test_update_check_and_the_plain_update_agree_on_a_stored_chain_the_binary_cannot_use(
    lines: Lines, ocx: OcxRunner, damage: str
) -> None:
    lines.push("org", "1.0.0", facts(region="eu"))
    lines.push("leaf", "1.0.0", extends(lines.ref("org")) + facts(team="pay"))
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    _damage_chain_pointer(ocx, damage)

    checked = update(ocx, "--check", check=False)
    plain = update(ocx, check=False)

    assert (checked.returncode, plain.returncode) == (88, 0), (checked.stderr, plain.stderr)
    assert update(ocx, "--check", check=False).returncode == 0, "the plain update repaired the chain"


def test_config_why_and_check_say_so_when_a_required_legacy_snapshot_is_deleted(
    lines: Lines, ocx: OcxRunner
) -> None:
    chains.push_legacy_line(ocx, lines.ref("leaf", "1.0.0"), lines.dir)
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    snapshot = ocx.ocx_home / "state" / "managed-config" / "snapshot.json"
    assert snapshot.exists(), "setup: the legacy refresh stores its snapshot"
    snapshot.unlink()

    _assert_required_tier_reported_unusable(ocx)


def test_update_check_and_the_plain_update_agree_on_a_deleted_legacy_snapshot(
    lines: Lines, ocx: OcxRunner
) -> None:
    chains.push_legacy_line(ocx, lines.ref("leaf", "1.0.0"), lines.dir)
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    (ocx.ocx_home / "state" / "managed-config" / "snapshot.json").unlink()

    checked = update(ocx, "--check", check=False)
    plain = update(ocx, check=False)

    assert (checked.returncode, plain.returncode) == (88, 0), (checked.stderr, plain.stderr)
    assert update(ocx, "--check", check=False).returncode == 0, "the plain update restored the snapshot"


def test_config_update_check_reports_a_torn_chain_instead_of_calling_it_drift(
    lines: Lines, ocx: OcxRunner
) -> None:
    lines.push("org", "1.0.0", facts(region="eu"))
    lines.push("leaf", "1.0.0", extends(lines.ref("org")) + facts(team="pay"))
    seed(ocx, lines.ref("leaf"))
    update(ocx)
    stored = sorted(
        (ocx.ocx_home / "state" / "config-chain" / "documents").glob("*.toml")
    )
    assert stored, "setup: the refresh stores its documents"
    stored[0].unlink()

    result = update(ocx, "--check", check=False)

    assert result.returncode == 88, result.stderr
    report = json.loads(result.stdout)
    assert report["status"] == "would_update", report
    assert report["drift"] is False, report
    assert "missing" in report["message"], report
    assert "unusable" in result.stderr, result.stderr
