# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `patch.v2` rule sets: push, sync, matching, modes, `patch why`, `patch test`.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` (7.3 to 7.5, 7.12.3,
7.13, 7.14, 9.7, 15.5), rule-set side.

Assertions follow the ADR (slugs and exit codes 9.7, report fields 7.14). Base packages are
pushed with the new binary, so their platform manifest carries
``org.opencontainers.image.version`` (the tag, variant stripped).
"""

from __future__ import annotations

import json
import shutil
import subprocess
import tomllib
from itertools import count
from pathlib import Path

import pytest

from src import chains, documents
from src import forward_proxy as forward_proxy_mod
from src.documents import condition, rule, rule_set
from src.helpers import make_package, make_package_with_entrypoints
from src.registry import (
    fetch_manifest_digest,
    fetch_manifest_from_registry,
    fetch_platform_manifest_digest,
    get_blob,
)
from src.registry_guard import RegistryGuard
from src.runner import OcxRunner, PackageInfo, current_platform
from src.toolchain_fixtures import run_in

pytestmark = pytest.mark.command("patch_push", "patch_sync", "patch_why", "patch_test")

VERSION = documents.VERSION_ANNOTATION
NO_ANNOTATIONS = ["--no-default-annotations"]


# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


class Rig:
    """Companions, bases and rule sets under one unique prefix, plus the host config that names the sources."""

    def __init__(self, ocx: OcxRunner, prefix: str, rules, tmp_path: Path) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.rules = rules
        self.tmp = tmp_path
        self._n = count()

    # -- fixtures -----------------------------------------------------------

    def companion(self, name: str, value: str = "on", platform: str = "any") -> str:
        """An env-only companion whose public variable is `CMP_<NAME>`; returns its reference."""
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
                    "value": value,
                    "visibility": "public",
                }
            ],
            cascade=False,
            platform=platform,
        )
        return f"{self.ocx.registry}/{repo}:1.0.0"

    def missing_companion(self, name: str = "ghost") -> str:
        return f"{self.ocx.registry}/{self.prefix}_c_{name}:1.0.0"

    def base(
        self,
        tag: str = "17.0.9",
        *,
        extra_push_args: list[str] | None = None,
        install: bool = True,
    ) -> PackageInfo:
        """A base package under a repository of its own; installed unless `install` is false."""
        repo = f"{self.prefix}_b{next(self._n)}"
        pkg = make_package(
            self.ocx,
            repo,
            tag,
            self.tmp,
            cascade=False,
            extra_push_args=extra_push_args,
        )
        if install:
            self.ocx.plain("package", "install", pkg.short)
        return pkg

    def use(self, *sources: str, facts: dict[str, str] | None = None) -> None:
        """Point the `$OCX_HOME` tier at the rule-set sources (and host facts)."""
        chains.write_facts(self.ocx, facts or {}, sources)

    # -- reads --------------------------------------------------------------

    def env(self, base: PackageInfo, *flags: str) -> dict[str, str]:
        result = self.ocx.run(*flags, "package", "env", base.short)
        return {e["key"]: e["value"] for e in json.loads(result.stdout)["items"]}

    def why(self, base: PackageInfo) -> dict:
        return self.ocx.json("patch", "why", base.short)

    def sync(self, *flags: str, check: bool = True):
        return self.ocx.run("patch", "sync", *flags, check=check)

    def push(
        self, toml: str, tag: str = "1.0.0", *, check: bool = True, **kwargs
    ) -> subprocess.CompletedProcess[str]:
        return documents.push_rule_set(
            self.ocx,
            self.rules.ref(tag),
            toml,
            self.rules.directory,
            check=check,
            **kwargs,
        )


@pytest.fixture()
def rig(ocx: OcxRunner, unique_repo: str, rule_set_repo, tmp_path: Path) -> Rig:
    return Rig(ocx, unique_repo, rule_set_repo, tmp_path)


def error_of(result) -> dict:
    return json.loads(result.stdout)["error"]


def glob_of(base: PackageInfo) -> str:
    return condition("package:identifier", "glob", f"*/{base.repo}")


def version_cond(*entries: str) -> str:
    return condition(f"annotation:{VERSION}", "version", list(entries))


def rule_named(report: dict, name: str) -> dict:
    for source in report["rule_sets"]:
        for entry in source["rules"]:
            if entry["name"] == name:
                return entry
    raise AssertionError(f"no rule {name!r} in {report['rule_sets']}")


def rule_set_entry(report: dict, rig: Rig) -> dict:
    """The `rule_sets[]` row of a sync report for the rig's repository."""
    rows = [r for r in report["rule_sets"] if rig.rules.repo in r["source"]]
    assert len(rows) == 1, report["rule_sets"]
    return rows[0]


def drop_blob(home: Path, digest: str) -> None:
    """Delete the store entry `blobs/<registry>/<alg>/<2hex>/<30hex>/` of `digest`; fails if nothing was there."""
    hex_part = digest.split(":", 1)[1]
    hits = [
        p
        for p in (home / "blobs").rglob(hex_part[2:32])
        if p.is_dir() and p.parent.name == hex_part[:2]
    ]
    assert hits, f"setup: no blob for {digest} under {home / 'blobs'}"
    for path in hits:
        shutil.rmtree(path)


def config_blob_digest(rig: Rig, tag: str = "1.0.0") -> str:
    manifest = fetch_manifest_from_registry(rig.ocx.registry, rig.rules.repo, tag)
    return manifest["config"]["digest"]


def has_tag(rig: Rig, tag: str) -> bool:
    try:
        fetch_manifest_digest(rig.ocx.registry, rig.rules.repo, tag)
    except RuntimeError:
        return False
    return True


def applies(rig: Rig, base: PackageInfo, name: str) -> bool:
    return f"CMP_{name.upper()}" in rig.env(base)


# ---------------------------------------------------------------------------
# patch push (ADR 7.3, 7.1.3, 7.14)
# ---------------------------------------------------------------------------


def test_patch_push_writes_rule_set_document_and_rolling_tags(rig: Rig) -> None:
    companion = rig.companion("a")
    toml = rule_set(
        rule("r", [companion], [condition("package:identifier", "glob", "*")])
    )

    report = json.loads(rig.push(toml, "1.2.0", cascade=True).stdout)

    assert report["kind"] == "patch_v2"
    assert set(report["tags_written"]) >= {"1.2.0", "1.2", "1", "latest"}
    manifest = fetch_manifest_from_registry(rig.ocx.registry, rig.rules.repo, "1.2.0")
    assert manifest["artifactType"] == documents.RULE_SET_TYPE
    assert manifest["config"]["mediaType"] == documents.RULE_SET_MEDIA
    assert manifest["layers"] == []
    assert manifest["annotations"][VERSION] == "1.2.0"


def _immutable_push(rig: Rig, proxy, toml: str, tag: str):
    rig.ocx.env["OCX_INSECURE_REGISTRIES"] = rig.ocx.registry
    proxied = {"HTTP_PROXY": proxy.url, "HTTPS_PROXY": proxy.url, "NO_PROXY": ""}
    return rig.push(toml, tag, cascade=True, check=False, env_overrides=proxied)


def test_patch_push_refused_tag_overwrite_is_81_and_a_retry_is_idempotent(
    rig: Rig,
) -> None:
    companion = rig.companion("a")
    toml = rule_set(
        rule("r", [companion], [condition("package:identifier", "glob", "*")])
    )
    rig.push(toml, "1.0.0", cascade=True)

    with forward_proxy_mod.running({}) as proxy:
        proxy.immutable_tags = True
        first = _immutable_push(rig, proxy, toml, "1.0.1")
        retry = _immutable_push(rig, proxy, toml, "1.0.1")

    for result in (first, retry):
        assert result.returncode == 81, result.stderr
        error = error_of(result)
        assert error["detail"] == "document_push_tag_overwrite_refused"
        assert "written: [1.0.1]" in error["message"], "the retry sees 1.0.1 as written"
        assert "not written: [1.0, 1, latest]" in error["message"]
        assert "re-run the same push" in error["message"]


def test_patch_push_inlines_script_and_sets_api(rig: Rig) -> None:
    companion = rig.companion("a")
    source = "def match(ctx):\n    return yes('always')\n"
    toml = rule_set(
        rule("scripted", [companion], [condition(None, "script", script="s.star")]),
        api=1,
    )

    rig.push(toml, scripts={"s.star": source})

    blob = get_blob(rig.ocx.registry, rig.rules.repo, config_blob_digest(rig))
    published = tomllib.loads(blob.decode())
    assert published["api"] == 1
    matcher = published["rule"][0]["when"][0]
    assert matcher["script"] == "s.star", "the file name stays as the display name"
    assert matcher["script_source"] == source


def test_patch_push_sets_api_to_lowest_generation_for_declarative_document(
    rig: Rig,
) -> None:
    companion = rig.companion("a")
    # The authored document omits no required key; the stored one states `api`.
    rig.push(
        rule_set(rule("r", [companion], [condition("fact:site", "present")]), api=1)
    )

    blob = get_blob(rig.ocx.registry, rig.rules.repo, config_blob_digest(rig))
    assert tomllib.loads(blob.decode())["api"] == 1


def test_patch_push_lints_unless_without_present_guard(rig: Rig) -> None:
    companion = rig.companion("a")
    toml = rule_set(
        rule(
            "unguarded",
            [companion],
            [condition("package:identifier", "glob", "*")],
            unless=[condition(f"annotation:{VERSION}", "version", "<17")],
        )
    )

    report = json.loads(rig.push(toml).stdout)

    assert [lint["rule"] for lint in report["lints"]] == ["unguarded"]
    assert report["lints"][0]["message"]
    assert has_tag(rig, "1.0.0"), "a lint is a warning, never a refusal"


def test_patch_push_lints_always_in_unless(rig: Rig) -> None:
    companion = rig.companion("a")
    toml = rule_set(
        rule(
            "never",
            [companion],
            [condition("package:identifier", "glob", "*")],
            unless=[condition(None, "always")],
        )
    )

    report = json.loads(rig.push(toml).stdout)

    assert [lint["rule"] for lint in report["lints"]] == ["never"]
    assert "always" in report["lints"][0]["message"]
    assert has_tag(rig, "1.0.0"), "a lint is a warning, never a refusal"


def test_patch_push_guarded_unless_has_no_lint(rig: Rig) -> None:
    companion = rig.companion("a")
    toml = rule_set(
        rule(
            "guarded",
            [companion],
            [
                condition("package:identifier", "glob", "*"),
                condition(f"annotation:{VERSION}", "present"),
            ],
            unless=[condition(f"annotation:{VERSION}", "version", "<17")],
        )
    )

    report = json.loads(rig.push(toml).stdout)

    assert not report.get("lints")


def test_patch_push_ocx_prefixed_tag_refused_64(rig: Rig) -> None:
    companion = rig.companion("a")
    toml = rule_set(rule("r", [companion], [condition("fact:x", "present")]))

    result = rig.push(toml, "__ocx.patch", check=False)

    assert result.returncode == 64
    assert error_of(result)["detail"] == "document_push_tag_invalid"
    assert not has_tag(rig, "__ocx.patch")


def test_patch_push_refuses_tag_holding_a_package_81(
    rig: Rig, ocx: OcxRunner, tmp_path: Path
) -> None:
    make_package(ocx, rig.rules.repo, "1.0.0", tmp_path, cascade=False)
    before = fetch_manifest_digest(ocx.registry, rig.rules.repo, "1.0.0")
    companion = rig.companion("a")
    toml = rule_set(rule("r", [companion], [condition("fact:x", "present")]))

    result = rig.push(toml, "1.0.0", check=False)

    assert result.returncode == 81
    assert error_of(result)["detail"] == "document_push_tag_kind_conflict"
    assert fetch_manifest_digest(ocx.registry, rig.rules.repo, "1.0.0") == before


@pytest.mark.parametrize(
    "body",
    [
        pytest.param(
            lambda c: rule_set(
                rule("dup", [c], [condition("fact:x", "present")]),
                rule("dup", [c], [condition("fact:x", "present")]),
            ),
            id="duplicate-rule-name",
        ),
        pytest.param(
            lambda c: rule_set(rule("r", [c], [condition("fact:x", "literal", [])])),
            id="empty-values",
        ),
        pytest.param(
            lambda c: rule_set(rule("r", [c], [condition("fact:x", "fuzzy", "a")])),
            id="unknown-kind",
        ),
        pytest.param(
            lambda c: rule_set(rule("r", [c], [condition("fact:x", "always")])),
            id="always-with-on",
        ),
        pytest.param(
            lambda c: rule_set(
                rule("r", [c], [condition("package:digest", "glob", "sha256:*")])
            ),
            id="digest-with-glob",
        ),
        pytest.param(
            lambda c: rule_set(
                rule("r", [c], [condition("fact:x", "version", ">>17")])
            ),
            id="bad-version-entry",
        ),
        pytest.param(
            lambda c: rule_set(rule("r", [], [condition("fact:x", "present")])),
            id="no-packages",
        ),
        pytest.param(
            lambda c: rule_set(
                rule("r", [c], [condition("package:identifier", "present")])
            ),
            id="present-on-package-field",
        ),
        pytest.param(
            lambda c: rule_set(rule("r", [c], [condition("fact:x", "present")]), api=0),
            id="api-zero",
        ),
        pytest.param(
            lambda c: rule_set(
                rule("r", [c], [condition("package:digest", "literal", "SHA256:AB")])
            ),
            id="digest-not-lowercase-hex",
        ),
        pytest.param(
            lambda c: rule_set(
                rule(
                    "r",
                    [c],
                    [condition("package:digest", "literal", "sha256:" + "0" * 63)],
                )
            ),
            id="digest-wrong-length",
        ),
    ],
)
def test_patch_push_invalid_rule_document_refused_65(rig: Rig, body) -> None:
    result = rig.push(body(rig.companion("a")), check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "rule_set_invalid"
    assert not has_tag(rig, "1.0.0"), "a refused document is never uploaded"


def test_patch_push_unresolvable_companion_warns_and_publishes(rig: Rig) -> None:
    ghost = rig.missing_companion()
    toml = rule_set(rule("r", [ghost], [condition("fact:x", "present")]))

    result = rig.push(toml)

    assert result.returncode == 0
    assert has_tag(rig, "1.0.0")
    assert ghost.rsplit("/", 1)[1].rsplit(":", 1)[0] in result.stderr, (
        "the warning names the companion that did not resolve"
    )


# ---------------------------------------------------------------------------
# patch sync (ADR 7.12.3, 7.14)
# ---------------------------------------------------------------------------


def test_patch_sync_pins_each_source_and_reports_rule_sets(
    rig: Rig, ocx: OcxRunner, tmp_path: Path
) -> None:
    companion = rig.companion("a")
    rig.rules.push(
        rule_set(
            rule("r", [companion], [condition("package:identifier", "glob", "*")])
        ),
        "1.0.0",
        cascade=True,
    )
    second_repo = f"{rig.prefix}_rules2"
    second = f"{ocx.registry}/{second_repo}:2.0.0"
    (tmp_path / "second").mkdir()
    documents.push_rule_set(
        ocx,
        second,
        rule_set(rule("s", [companion], [condition("fact:x", "present")])),
        tmp_path / "second",
    )
    base = rig.base()
    rig.use(rig.rules.ref(), second)

    report = json.loads(rig.sync().stdout)

    rows = {row["source"]: row for row in report["rule_sets"]}
    assert len(rows) == 2
    for row in rows.values():
        assert row["status"] == "pinned"
        assert row["digest"].startswith("sha256:")
    assert rows[second]["version"] == "2.0.0"
    assert applies(rig, base, "a")


def test_patch_sync_second_run_reports_unchanged(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [condition("fact:x", "present")])))
    rig.use(rig.rules.ref())
    rig.sync()

    report = json.loads(rig.sync().stdout)

    assert rule_set_entry(report, rig)["status"] == "unchanged"


def test_patch_sync_matrix_skips_a_platform_the_companion_does_not_ship(
    rig: Rig,
) -> None:
    companion = rig.companion("one", platform="linux/amd64")
    rig.rules.push(
        rule_set(rule("r", [companion], [condition("package:identifier", "glob", "*")]))
    )
    # Base first: installing it under the rule would need the linux/amd64-only companion on this host.
    rig.base()
    rig.use(rig.rules.ref())

    result = rig.sync()

    assert result.returncode == 0, result.stderr
    assert "linux/arm64" in result.stderr, "the skip names the platform"


def test_patch_sync_explicit_platform_without_a_companion_build_is_79(
    rig: Rig,
) -> None:
    companion = rig.companion("one", platform="linux/amd64")
    rig.rules.push(
        rule_set(rule("r", [companion], [condition("package:identifier", "glob", "*")]))
    )
    # Base first: installing it under the rule would need the linux/amd64-only companion on this host.
    rig.base()
    rig.use(rig.rules.ref())

    result = rig.sync("-p", "linux/arm64", check=False)

    assert result.returncode == 79, result.stderr


def test_patch_sync_warm_run_requests_manifests_and_no_blob(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [condition("fact:x", "present")])))
    rig.use(rig.rules.ref())
    rig.ocx.env["OCX_INSECURE_REGISTRIES"] = rig.ocx.registry
    proxied = {"HTTP_PROXY": "", "HTTPS_PROXY": "", "NO_PROXY": ""}

    with forward_proxy_mod.running({}) as proxy:
        proxied["HTTP_PROXY"] = proxied["HTTPS_PROXY"] = proxy.url
        rig.ocx.run("patch", "sync", env_overrides=proxied)
        cold = proxy.registry_calls()
        proxy.requests.clear()
        rig.ocx.run("patch", "sync", env_overrides=proxied)
        warm = proxy.registry_calls()

    assert (len(cold[0]), len(cold[1])) == (1, 1), (
        "cold: one manifest and one blob per rule set"
    )
    assert (len(warm[0]), len(warm[1])) == (1, 0), (
        "warm: the tag is resolved; the stored blob is not fetched (ADR 7.9)"
    )


def test_patch_sync_unreachable_source_keeps_last_pin(
    rig: Rig, registry_guard: RegistryGuard
) -> None:
    companion = rig.companion("a")
    rig.rules.push(
        rule_set(rule("r", [companion], [condition("package:identifier", "glob", "*")]))
    )
    base = rig.base()
    rig.use(rig.rules.ref())
    rig.sync()
    assert applies(rig, base, "a")

    registry_guard.deny(rig.ocx)
    result = rig.sync(check=False)

    assert result.returncode == 75
    assert registry_guard.count > 0, "the sync reached for the registry"
    assert "CMP_A" in rig.env(base, "--offline"), (
        "the last pin keeps composing after a failed sync"
    )


def test_patch_sync_absent_source_tag_exits_79_and_pins_the_others(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(
        rule_set(rule("r", [companion], [condition("package:identifier", "glob", "*")]))
    )
    base = rig.base()
    rig.use(rig.rules.ref(), rig.rules.ref("9.9.9"))

    result = rig.sync(check=False)

    assert result.returncode == 79
    rig.use(rig.rules.ref())
    assert "CMP_A" in rig.env(base, "--offline"), (
        "every source is attempted; the one that resolved was pinned"
    )


def test_patch_sync_partial_failure_reports_every_source_and_keeps_the_exit_code(
    rig: Rig,
) -> None:
    companion = rig.companion("a")
    rig.rules.push(
        rule_set(rule("r", [companion], [condition("package:identifier", "glob", "*")]))
    )
    rig.rules.push_raw("this is = [not a rule set", tag="2.0.0")
    good, absent, malformed = (
        rig.rules.ref(),
        rig.rules.ref("9.9.9"),
        rig.rules.ref("2.0.0"),
    )
    # Source order decides the exit code: the absent source (79) fails before the malformed one (65).
    rig.use(good, absent, malformed)

    as_json = rig.sync(check=False)
    plain = rig.ocx.plain("patch", "sync", check=False)

    assert as_json.returncode == plain.returncode == 79
    report = json.loads(as_json.stdout)
    assert "error" not in report
    rows = {r["source"]: r for r in report["rule_sets"]}
    assert rows[good]["status"] == "pinned"
    assert rows[absent]["status"] == rows[malformed]["status"] == "failed"
    assert "not in the registry" in rows[absent]["message"]
    assert "not valid TOML" in rows[malformed]["message"]
    assert rows[absent]["detail"] == "document_not_found"
    assert rows[malformed]["detail"] == "rule_set_invalid"
    assert good in plain.stdout and absent in plain.stdout
    assert rows[absent]["message"] in plain.stdout

    rig.use(good, malformed, absent)
    swapped = rig.sync(check=False)
    assert swapped.returncode == 65, "the first failure in source order wins"


def test_patch_sync_offline_is_refused_81(rig: Rig) -> None:
    result = rig.ocx.run("--offline", "patch", "sync", check=False)

    assert result.returncode == 81
    assert error_of(result)["detail"] == "offline_mode"


# ---------------------------------------------------------------------------
# composing offline from pins (ADR 7.4.6, 7.12.3)
# ---------------------------------------------------------------------------


def test_rule_matches_locked_install_offline_by_annotation(rig: Rig) -> None:
    hit = rig.companion("hit")
    miss = rig.companion("miss")
    rig.rules.push(
        rule_set(
            rule("line", [hit], [version_cond("17")]),
            rule("other-line", [miss], [version_cond("21")]),
        )
    )
    base = rig.base("17.0.9")
    digest = fetch_platform_manifest_digest(
        rig.ocx.registry, base.repo, base.tag, platform=base.platform
    )
    by_digest = f"{rig.ocx.registry}/{base.repo}@{digest}"
    rig.ocx.plain("package", "install", by_digest)
    rig.use(rig.rules.ref())
    rig.sync()

    offline = rig.ocx.run("--offline", "package", "env", by_digest)
    keys = {e["key"] for e in json.loads(offline.stdout)["items"]}
    assert "CMP_HIT" in keys
    assert "CMP_MISS" not in keys
    run = rig.ocx.plain("--offline", "package", "exec", by_digest, "--", "env")
    assert "CMP_HIT=on" in run.stdout, "exec composes the same companion as env"


def test_offline_source_without_pin_fails_78(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [version_cond("17")])))
    base = rig.base("17.0.9")
    rig.use(rig.rules.ref())

    result = rig.ocx.run("--offline", "package", "env", base.short, check=False)

    assert result.returncode == 78
    assert error_of(result)["detail"] == "patch_source_unsynced"


def test_offline_missing_rule_set_blob_fails_78_and_online_command_repairs(
    rig: Rig,
) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [version_cond("17")])))
    base = rig.base("17.0.9")
    rig.use(rig.rules.ref())
    rig.sync()
    drop_blob(rig.ocx.ocx_home, config_blob_digest(rig))

    offline = rig.ocx.run("--offline", "package", "env", base.short, check=False)

    assert offline.returncode == 78
    assert error_of(offline)["detail"] == "patch_source_unsynced"
    assert "CMP_A" in rig.env(base), (
        "an online command fetches the pinned digest again, with no tag resolve"
    )
    assert "CMP_A" in rig.env(base, "--offline")


# ---------------------------------------------------------------------------
# patch why (ADR 7.13, 7.14)
# ---------------------------------------------------------------------------


def test_patch_why_shows_rule_outcomes_and_reasons(rig: Rig) -> None:
    a, b, c, d = (rig.companion(n) for n in "abcd")
    rig.rules.push_raw(
        rule_set(
            rule("matched", [a], [version_cond("17")]),
            rule("not-matched", [b], [version_cond("21")]),
            rule(
                "excluded",
                [c],
                [version_cond("17")],
                unless=[condition("fact:site", "literal", "lab")],
            ),
            rule("cannot", [d], [condition("fact:site", "fuzzy", "x")]),
        )
    )
    base = rig.base("17.0.9")
    rig.use(rig.rules.ref(), facts={"site": "lab"})
    rig.sync()

    report = rig.why(base)

    outcomes = {
        n: rule_named(report, n)
        for n in ("matched", "not-matched", "excluded", "cannot")
    }
    assert outcomes["matched"]["status"] == "matched"
    assert outcomes["matched"]["packages"] == [a]
    assert outcomes["not-matched"]["status"] == "not_matched"
    assert outcomes["not-matched"]["deciding_condition"] == {"list": "when", "position": 0}
    assert outcomes["excluded"]["status"] == "excluded"
    assert outcomes["excluded"]["deciding_condition"] == {"list": "unless", "position": 0}
    assert outcomes["cannot"]["status"] == "cannot_evaluate"
    assert outcomes["cannot"]["detail"] == "unknown_kind"
    assert all(o["mode"] == "required" for o in outcomes.values()), "the default mode"
    assert all(o["message"] for o in outcomes.values())
    source = report["rule_sets"][0]
    assert source["source"].endswith(f"{rig.rules.repo}:1.0.0")
    assert source["digest"].startswith("sha256:")


def test_package_without_version_annotation_answers_no_with_reason(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("by-version", [companion], [version_cond("17")])))
    base = rig.base("17.0.9", extra_push_args=NO_ANNOTATIONS)
    rig.use(rig.rules.ref())
    rig.sync()

    entry = rule_named(rig.why(base), "by-version")

    assert entry["status"] == "not_matched"
    assert "detail" not in entry, "an absent value is an ordinary no, not cannot-evaluate"
    assert VERSION in entry["message"]
    assert "absent" in entry["message"]
    assert not applies(rig, base, "a")


def test_patch_why_lists_unannotated_bases(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [version_cond("17")])))
    bare = rig.base("17.0.9", extra_push_args=NO_ANNOTATIONS)
    annotated = rig.base("17.0.9")
    rig.use(rig.rules.ref())
    rig.sync()

    listed = json.dumps(rig.why(bare)["unannotated_bases"])
    assert bare.repo in listed
    # An empty list is omitted from the report, like every other empty additive field.
    assert annotated.repo not in json.dumps(rig.why(annotated).get("unannotated_bases", []))


def test_patch_why_reports_world_and_ignored_statements(
    rig: Rig, ocx: OcxRunner, tmp_path: Path
) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [version_cond("17")])))
    base = rig.base("17.0.9")

    # One tier naming both worlds: v2 wins, the registry statement is ignored.
    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nregistry = "{ocx.registry}/legacy"\nsources = ["{rig.rules.ref()}"]\n'
    )
    both = rig.why(base)
    assert both["world"] == "v2"
    assert both["decided_by"]
    assert any(
        i["key"].startswith("patches.registry") and i["tier"] for i in both["ignored_statements"]
    )

    # A nearer tier naming only a registry beats a farther tier's sources: v1.
    # `$OCX_HOME` is the farther tier and `OCX_CONFIG` the nearer: the user tier's directory is per-OS
    # (`~/Library/Application Support`, `%APPDATA%`) and cannot be redirected from here.
    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nsources = ["{rig.rules.ref()}"]\n'
    )
    near = tmp_path / "near-config.toml"
    near.write_text(f'[patches]\nregistry = "{ocx.registry}/legacy"\n')
    ocx.env["OCX_CONFIG"] = str(near)
    legacy = rig.why(base)
    assert legacy["world"] == "v1"
    assert any(i["key"].startswith("patches.sources") for i in legacy["ignored_statements"])
    assert not legacy.get("rule_sets")


# ---------------------------------------------------------------------------
# mode matrix (ADR 7.4.3 to 7.4.5)
# ---------------------------------------------------------------------------

UNKNOWN_KIND = condition("fact:site", "fuzzy", "x")


def unknown_kind_setup(rig: Rig, mode: str | None) -> PackageInfo:
    companion = rig.companion("a")
    rig.rules.push_raw(rule_set(rule("future", [companion], [UNKNOWN_KIND], mode=mode)))
    base = rig.base()
    rig.use(rig.rules.ref())
    return base


def test_strict_rule_with_unknown_kind_fails_command_82(rig: Rig) -> None:
    base = unknown_kind_setup(rig, "strict")

    result = rig.ocx.run("package", "env", base.short, check=False)

    assert result.returncode == 82
    error = error_of(result)
    assert error["detail"] == "patch_rule_unsupported"
    assert "future" in json.dumps(error), "the failing rule is named (context.rules[])"


def test_required_rule_with_unknown_kind_warns_and_skips_and_sync_reports_it(
    rig: Rig,
) -> None:
    base = unknown_kind_setup(rig, "required")

    result = rig.ocx.run("package", "env", base.short)

    assert "CMP_A" not in {e["key"] for e in json.loads(result.stdout)["items"]}
    assert "future" in result.stderr, "one warning naming the rule"
    sync = json.loads(rig.sync().stdout)
    assert rule_set_entry(sync, rig)["unsupported_rules"] == [
        {"name": "future", "detail": "unknown_kind"}
    ]
    entry = rule_named(rig.why(base), "future")
    assert (entry["status"], entry["detail"]) == ("cannot_evaluate", "unknown_kind")


def test_optional_rule_with_unknown_kind_skips_silently(rig: Rig) -> None:
    base = unknown_kind_setup(rig, "optional")

    result = rig.ocx.run("package", "env", base.short)

    assert "future" not in result.stderr
    assert "CMP_A" not in {e["key"] for e in json.loads(result.stdout)["items"]}
    assert rule_named(rig.why(base), "future")["detail"] == "unknown_kind", (
        "a skipped optional rule is still shown by `patch why`"
    )


def test_default_mode_is_required(rig: Rig) -> None:
    base = unknown_kind_setup(rig, None)

    result = rig.ocx.run("package", "env", base.short)

    assert result.returncode == 0
    assert rule_named(rig.why(base), "future")["mode"] == "required"


def test_unknown_mode_string_behaves_as_required_with_unknown_parameter(
    rig: Rig,
) -> None:
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(rule("odd", [companion], [version_cond("17")], mode="lenient"))
    )
    base = rig.base()
    rig.use(rig.rules.ref())

    result = rig.ocx.run("package", "env", base.short)

    assert result.returncode == 0
    entry = rule_named(rig.why(base), "odd")
    assert entry["mode"] == "required"
    assert (entry["status"], entry["detail"]) == ("cannot_evaluate", "unknown_parameter")


def test_unsupported_api_is_cannot_evaluate_for_every_rule(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(rule("r", [companion], [version_cond("17")], mode="strict"), api=99)
    )
    base = rig.base()
    rig.use(rig.rules.ref())

    result = rig.ocx.run("package", "env", base.short, check=False)

    assert result.returncode == 82
    assert error_of(result)["detail"] == "patch_rule_unsupported"
    assert rule_named(rig.why(base), "r")["detail"] == "unsupported_api"


def test_strict_invalid_value_fails_65_rule_set_invalid(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(
            rule(
                "bad",
                [companion],
                [condition("fact:site", "literal", [])],
                mode="strict",
            )
        )
    )
    base = rig.base()
    rig.use(rig.rules.ref())

    result = rig.ocx.run("package", "env", base.short, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "rule_set_invalid"


def test_strict_subject_incomplete_fails_65(rig: Rig) -> None:
    companion = rig.companion("a")
    key = "com.test.big"
    rig.rules.push(
        rule_set(
            rule(
                "reads-big",
                [companion],
                [condition(f"annotation:{key}", "literal", "x")],
                mode="strict",
            )
        )
    )
    base = rig.base(extra_push_args=["--annotation", f"{key}={'x' * 5000}"])
    rig.use(rig.rules.ref())

    result = rig.ocx.run("package", "env", base.short, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "patch_subject_incomplete"


def test_strict_rule_that_clearly_does_not_apply_never_fails_the_command(
    rig: Rig,
) -> None:
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(
            rule(
                "elsewhere",
                [companion],
                [
                    condition("package:identifier", "glob", "*/no-such-repository"),
                    UNKNOWN_KIND,
                ],
                mode="strict",
            )
        )
    )
    base = rig.base()
    rig.use(rig.rules.ref())

    result = rig.ocx.run("package", "env", base.short)

    assert result.returncode == 0
    assert rule_named(rig.why(base), "elsewhere")["status"] == "not_matched", (
        "a definite no in `when` outranks a cannot-evaluate condition"
    )


def test_unknown_kind_inside_unless_never_widens_the_rule(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(rule("r", [companion], [version_cond("17")], unless=[UNKNOWN_KIND]))
    )
    base = rig.base()
    rig.use(rig.rules.ref())

    assert not applies(rig, base, "a")
    assert rule_named(rig.why(base), "r")["status"] == "cannot_evaluate"


def test_strictest_mode_wins_when_two_rules_name_one_unavailable_companion(
    rig: Rig,
) -> None:
    ghost = rig.missing_companion()
    optional_only = rule("soft", [ghost], [version_cond("17")], mode="optional")
    required = rule("hard", [ghost], [version_cond("17")], mode="required")
    rig.rules.push_raw(rule_set(optional_only))
    base = rig.base()
    rig.use(rig.rules.ref())
    assert rig.ocx.run("package", "env", base.short).returncode == 0, (
        "an optional rule alone skips the unavailable companion"
    )

    rig.rules.push_raw(rule_set(optional_only, required), tag="1.0.1")
    rig.use(rig.rules.ref("1.0.1"))
    result = rig.ocx.run("package", "env", base.short, check=False)

    assert result.returncode != 0, "the strictest mode of the matching rules decides"


# ---------------------------------------------------------------------------
# Matching (ADR 7.4.1, 7.5)
# ---------------------------------------------------------------------------


def test_rule_matches_digest_installed_package_by_package_digest(rig: Rig) -> None:
    hit = rig.companion("hit")
    miss = rig.companion("miss")
    base = rig.base(install=False)
    digest = fetch_platform_manifest_digest(
        rig.ocx.registry, base.repo, base.tag, platform=base.platform
    )
    rig.rules.push(
        rule_set(
            rule("exact", [hit], [condition("package:digest", "literal", digest)]),
            rule(
                "wrong",
                [miss],
                [condition("package:digest", "literal", "sha256:" + "0" * 64)],
            ),
        )
    )
    by_digest = f"{rig.ocx.registry}/{base.repo}@{digest}"
    rig.use(rig.rules.ref())
    rig.ocx.plain("package", "install", by_digest)

    keys = {
        e["key"]
        for e in json.loads(rig.ocx.run("package", "env", by_digest).stdout)["items"]
    }

    assert "CMP_HIT" in keys
    assert "CMP_MISS" not in keys


@pytest.mark.parametrize(
    ("entry", "tag", "expected"),
    [
        ("17", "17.0.9-rc1", True),
        (">=17", "17.0.0-rc1", True),
        ("<17", "17.0.0-rc1", False),
        # Rule 6: an entry that writes no prerelease leaves it a wildcard (only a stated build pins "none").
        ("17.0.9", "17.0.9-rc1", True),
        ("17.0.9_9", "17.0.9-rc1_9", False),
        ("17.0", "17.1.0", False),
    ],
)
def test_version_line_matches_prerelease_of_line(
    rig: Rig, entry: str, tag: str, expected: bool
) -> None:
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("line", [companion], [version_cond(entry)])))
    base = rig.base(tag)
    rig.use(rig.rules.ref())

    assert applies(rig, base, "a") is expected


@pytest.mark.requires_testing_build
def test_fact_from_system_tier_cannot_be_overridden_by_user(
    rig: Rig, ocx: OcxRunner, tmp_path: Path
) -> None:
    companion = rig.companion("a")
    rig.rules.push(
        rule_set(
            rule("lab-only", [companion], [condition("fact:site", "literal", "lab")])
        )
    )
    base = rig.base()
    system = tmp_path / "system-config.toml"
    system.write_text(
        f'[facts]\nsite = "lab"\n\n[patches]\nsources = ["{rig.rules.ref()}"]\n'
    )
    ocx.env["__OCX_TESTING_SYSTEM_CONFIG"] = str(system)
    rig.use(facts={"site": "muc"})

    assert applies(rig, base, "a"), (
        "the system tier's fact is locked against `$OCX_HOME`"
    )
    fact = next(f for f in ocx.json("config", "why")["facts"] if f["name"] == "site")
    assert fact["value"] == "lab"


def test_unless_present_guard_keeps_unannotated_package_unpatched(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push(
        rule_set(
            rule(
                "guarded",
                [companion],
                [
                    condition("package:identifier", "glob", "*"),
                    condition(f"annotation:{VERSION}", "present"),
                ],
                unless=[version_cond("<17")],
            )
        )
    )
    bare = rig.base("17.0.9", extra_push_args=NO_ANNOTATIONS)
    old = rig.base("16.0.2")
    new = rig.base("18.0.1")
    rig.use(rig.rules.ref())

    assert not applies(rig, bare, "a"), "no annotation: the `present` guard says no"
    assert not applies(rig, old, "a"), "annotated below the bound: `unless` removes it"
    assert applies(rig, new, "a")


def test_rule_matches_under_any_identity_and_unions_companions(rig: Rig) -> None:
    a, b = rig.companion("a"), rig.companion("b")
    base = rig.base(install=False)
    rig.rules.push(
        rule_set(
            rule("one", [a], [glob_of(base)]),
            rule("two", [b], [glob_of(base), version_cond("17")]),
        )
    )
    rig.ocx.plain("package", "install", base.short)
    rig.use(rig.rules.ref())

    assert {"CMP_A", "CMP_B"} <= set(rig.env(base))


def test_always_matcher_applies_the_companion_to_every_package(rig: Rig) -> None:
    a = rig.companion("a")
    base = rig.base()
    rig.rules.push(rule_set(rule("everywhere", [a], [condition(None, "always")])))
    rig.use(rig.rules.ref())

    assert applies(rig, base, "a")
    assert rule_named(rig.why(base), "everywhere")["status"] == "matched"


# ---------------------------------------------------------------------------
# Rolling tags (ADR 7.1.3)
# ---------------------------------------------------------------------------


def test_rule_set_rolling_tag_moves_on_sync(rig: Rig) -> None:
    first, second = rig.companion("first"), rig.companion("second")
    rig.rules.push(rule_set(rule("r", [first], [glob_of_any()])), "1.0.0", cascade=True)
    base = rig.base()
    rig.use(rig.rules.ref("1"))
    synced = json.loads(rig.sync().stdout)
    before = rule_set_entry(synced, rig)
    assert before["version"] == "1.0.0"
    assert "CMP_FIRST" in rig.env(base)

    rig.rules.push(
        rule_set(rule("r", [second], [glob_of_any()])), "1.1.0", cascade=True
    )
    after = rule_set_entry(json.loads(rig.sync().stdout), rig)

    assert after["status"] == "pinned"
    assert after["version"] == "1.1.0"
    assert after["digest"] != before["digest"]
    keys = rig.env(base, "--offline")
    assert "CMP_SECOND" in keys and "CMP_FIRST" not in keys


def glob_of_any() -> str:
    return condition("package:identifier", "glob", "*")


def test_rule_set_prerelease_push_writes_no_rolling_tag(rig: Rig) -> None:
    companion = rig.companion("a")
    toml = rule_set(rule("r", [companion], [glob_of_any()]))
    rig.push(toml, "1.0.0", cascade=True)
    stable = fetch_manifest_digest(rig.ocx.registry, rig.rules.repo, "latest")

    report = json.loads(rig.push(toml + "# rc\n", "2.0.0-rc1", cascade=True).stdout)

    assert report["tags_written"] == ["2.0.0-rc1"]
    assert not has_tag(rig, "2") and not has_tag(rig, "2.0")
    assert fetch_manifest_digest(rig.ocx.registry, rig.rules.repo, "latest") == stable


# ---------------------------------------------------------------------------
# World, launcher, recovery
# ---------------------------------------------------------------------------


def test_patch_world_v1_unchanged_without_sources(
    rig: Rig, ocx: OcxRunner, registry: str, tmp_path: Path
) -> None:
    companion = rig.companion("legacy")
    base = rig.base(install=False)
    descriptor = tmp_path / "descriptor.json"
    descriptor.write_text(
        json.dumps({"version": 1, "rules": [{"match": "*", "packages": [companion]}]})
    )
    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nregistry = "{registry}/{rig.prefix}_v1"\nrequired = true\n'
    )
    ocx.plain("patch", "push", "--legacy", str(descriptor), "--base", base.fq)
    ocx.plain("package", "install", base.short)

    assert "CMP_LEGACY" in rig.env(base)
    report = rig.why(base)
    assert report["world"] == "v1"
    assert not report.get("ignored_statements")
    assert not report.get("rule_sets")
    assert {i["key"] for i in report["items"]} >= {"CMP_LEGACY"}


def test_unreadable_ocx_patches_is_not_read_when_a_tier_decides_the_world(
    rig: Rig, ocx: OcxRunner, registry: str
) -> None:
    """ADR 7.13: `OCX_PATCHES` is the farthest statement and is consulted only when no tier makes one."""
    base = rig.base()
    env = {**ocx.env, "OCX_PATCHES": "{}"}

    def run_env() -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(ocx.binary), "package", "env", base.short],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )

    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nregistry = "{registry}/{rig.prefix}_v1"\n'
    )
    v1 = run_env()
    assert v1.returncode == 0, f"v1 tier decides: {v1.stderr}"

    rig.rules.push(rule_set(rule("any", [rig.companion("a")], [glob_of(base)])))
    rig.use(rig.rules.ref())
    rig.sync()
    v2 = run_env()
    assert v2.returncode == 0, f"v2 tier decides: {v2.stderr}"


def test_launcher_sees_same_facts_and_identities_as_exec(
    rig: Rig, ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    companion = rig.companion("a")
    base = make_package_with_entrypoints(
        ocx, f"{unique_repo}_ep", tmp_path, entrypoints={"showenv": {"command": "env"}}
    )
    ocx.plain("package", "install", base.short)
    rig.rules.push(
        rule_set(
            rule(
                "lab",
                [companion],
                [glob_of(base), condition("fact:site", "literal", "lab")],
            )
        )
    )
    rig.use(rig.rules.ref(), facts={"site": "lab"})
    project = tmp_path / "project"
    project.mkdir()
    (project / "ocx.toml").write_text(f'[tools]\ntool = "{base.fq}"\n')

    def run(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(ocx.binary), *args],
            cwd=project,
            capture_output=True,
            text=True,
            env=ocx.env,
            check=False,
        )

    assert run("lock").returncode == 0
    direct = run("exec", "--", "env")
    launched = run("exec", "--", "showenv")

    assert "CMP_A=on" in direct.stdout
    assert "CMP_A=on" in launched.stdout, (
        "the launcher re-derives the same facts and identities as exec"
    )


def test_clean_keeps_rule_set_companion_of_foreign_platform_pull(rig: Rig, tmp_path: Path) -> None:
    """`ocx clean` keeps the companion build a `pull -p <other>` installed, not only the host's."""
    host = current_platform()
    foreign = "linux/arm64" if host != "linux/arm64" else "linux/amd64"
    base_repo = f"{rig.prefix}_foreign_base"
    for platform in (host, foreign):
        # One bundle directory per build, or the second overwrites the first.
        rig.tmp = tmp_path / platform.replace("/", "_")
        rig.tmp.mkdir()
        companion = rig.companion("a", value=platform, platform=platform)
        make_package(rig.ocx, base_repo, "1.0.0", rig.tmp, platform=platform, cascade=True)
    project = tmp_path / "project"
    project.mkdir()
    (project / "ocx.toml").write_text(f'[tools]\ntool = "{rig.ocx.registry}/{base_repo}:1.0.0"\n')
    assert run_in(rig.ocx, project, "lock").returncode == 0
    rig.push(rule_set(rule("a", [companion], [condition("package:identifier", "glob", f"*/{base_repo}")])))
    rig.use(rig.rules.ref())
    pull = run_in(rig.ocx, project, "pull", "-p", foreign)
    assert pull.returncode == 0, pull.stderr

    clean = run_in(rig.ocx, project, "clean")
    assert clean.returncode == 0, clean.stderr

    result = run_in(rig.ocx, project, "--offline", "--format", "json", "env", "-p", foreign)
    assert result.returncode == 0, result.stderr
    assert {e["key"]: e["value"] for e in json.loads(result.stdout)["items"]}["CMP_A"] == foreign


def test_recovery_commands_run_while_rule_set_is_broken(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(
            rule(
                "future",
                [companion],
                [condition("package:identifier", "fuzzy", "*")],
                mode="strict",
            )
        )
    )
    base = rig.base()
    rig.use(rig.rules.ref())
    assert rig.ocx.run("package", "env", base.short, check=False).returncode == 82

    for command in (
        ("patch", "sync"),
        ("--global", "patch", "freeze"),
        ("clean", "--force"),
    ):
        result = rig.ocx.run(*command, check=False)
        assert result.returncode == 0, (
            f"{command} must not compose patches: {result.stderr}"
        )

    fixed = rig.companion("fixed")
    rig.rules.push(
        rule_set(rule("future", [fixed], [glob_of_any()])), "1.0.1", cascade=False
    )
    rig.use(rig.rules.ref("1.0.1"))
    assert rig.sync().returncode == 0, "a broken rule set never blocks its replacement"
    assert "CMP_FIXED" in rig.env(base)


# ---------------------------------------------------------------------------
# patch test (ADR 7.14)
# ---------------------------------------------------------------------------


def authored_rules(tmp_path: Path, companion: str) -> Path:
    body = rule_set(
        rule(
            "lab",
            [companion],
            [glob_of_any(), condition("fact:site", "literal", "lab")],
        ),
        rule("by-version", [companion], [version_cond("17")]),
    )
    return documents.write_document(tmp_path, "authored-rules.toml", body)


def test_patch_test_rules_reports_outcomes_without_registry_write(
    rig: Rig, tmp_path: Path
) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9", install=False)
    file = authored_rules(tmp_path, companion)

    report = rig.ocx.json(
        "patch", "test", "--base", base.fq, "--fact", "site=lab", str(file)
    )

    outcomes = {r["name"]: r["status"] for r in report["rules"]}
    assert outcomes == {"lab": "matched", "by-version": "matched"}
    assert not has_tag(rig, "1.0.0"), "nothing is pushed"
    pins = rig.ocx.ocx_home / "state" / "patch-rule-sets"
    assert not pins.exists() or not any(pins.iterdir()), "no pin is written"


def test_patch_test_rules_fact_flag_changes_outcome(rig: Rig, tmp_path: Path) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9", install=False)
    file = authored_rules(tmp_path, companion)

    report = rig.ocx.json(
        "patch", "test", "--base", base.fq, "--fact", "site=muc", str(file)
    )

    lab = next(r for r in report["rules"] if r["name"] == "lab")
    assert lab["status"] == "not_matched"
    assert "muc" in lab["message"]


def test_patch_test_rules_overrides_a_configured_fact(rig: Rig, tmp_path: Path) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9", install=False)
    file = authored_rules(tmp_path, companion)
    rig.use(facts={"site": "muc"})

    report = rig.ocx.json(
        "patch", "test", "--base", base.fq, "--fact", "site=lab", str(file)
    )

    assert (
        next(r for r in report["rules"] if r["name"] == "lab")["status"] == "matched"
    )


def test_patch_test_rules_lists_unannotated_bases(rig: Rig, tmp_path: Path) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9", extra_push_args=NO_ANNOTATIONS, install=False)
    file = authored_rules(tmp_path, companion)

    report = rig.ocx.json("patch", "test", "--base", base.fq, str(file))

    assert base.repo in json.dumps(report["unannotated_bases"])


def test_patch_test_registry_without_legacy_refused(rig: Rig, tmp_path: Path) -> None:
    """A rule document names no patch registry, so `--registry` must not silently do nothing."""
    companion = rig.companion("a")
    base = rig.base(install=False)
    file = authored_rules(tmp_path, companion)

    words = ("patch", "test", "--base", base.fq, "--registry", "h.example/p")
    result = rig.ocx.run(*words, str(file), check=False)
    with_fact = rig.ocx.run(*words, "--fact", "site=lab", str(file), check=False)

    assert (result.returncode, with_fact.returncode) == (64, 64)
    assert "--legacy" in result.stderr


def test_patch_test_requires_a_base_and_a_file(rig: Rig, tmp_path: Path) -> None:
    base = rig.base(install=False)
    file = authored_rules(tmp_path, rig.companion("a"))

    without_file = rig.ocx.run("patch", "test", "--base", base.fq, check=False)
    without_base = rig.ocx.run("patch", "test", str(file), check=False)

    assert (without_file.returncode, without_base.returncode) == (64, 64)
    assert "<FILE>" in without_file.stderr
    assert "--base <BASE-ID>" in without_base.stderr


def test_patch_test_fact_with_descriptor_refused(rig: Rig, tmp_path: Path) -> None:
    base = rig.base(install=False)
    descriptor = tmp_path / "descriptor.json"
    descriptor.write_text(json.dumps({"version": 1, "rules": []}))

    result = rig.ocx.run(
        "patch",
        "test",
        "--legacy", "--base",
        base.fq,
        "--fact",
        "a=b",
        str(descriptor),
        check=False,
    )

    assert result.returncode == 64


# ---------------------------------------------------------------------------
# Plain output safety
# ---------------------------------------------------------------------------


RLO = chr(0x202E)


HOSTILE_VERSION = "1\x1b]52;c;QUJD\x07\nFAKE" + RLO
HOSTILE_NAME = "n\\u001b]8;;http://x\\u0007a\\u000dme\\u202e\\u200b"
RAW_BYTES = ("\x1b", "\x07", "\r", RLO, "\u200b")


def test_patch_plain_output_escapes_hostile_versions(rig: Rig) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9")
    rig.rules.push_raw(
        rule_set(rule("clean", [companion], [glob_of(base)])), version=HOSTILE_VERSION
    )
    rig.use(rig.rules.ref())

    outputs = [
        rig.ocx.plain("patch", "sync").stdout,
        rig.ocx.plain("patch", "why", base.short).stdout,
    ]

    for out in outputs:
        for raw in RAW_BYTES:
            assert raw not in out, f"raw {raw!r} in {out!r}"
        assert not any(line.startswith("FAKE") for line in out.splitlines()), out


def test_show_patches_plain_output_escapes_a_hostile_version(rig: Rig) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9")
    rig.rules.push_raw(
        rule_set(rule("clean", [companion], [glob_of(base)])), version=HOSTILE_VERSION
    )
    rig.use(rig.rules.ref())
    rig.ocx.plain("patch", "sync")

    out = rig.ocx.plain("package", "env", "--show-patches", base.short).stdout

    assert "CMP_A" in out, out
    for raw in RAW_BYTES:
        assert raw not in out, f"raw {raw!r} in {out!r}"


def test_a_hostile_rule_name_is_refused_without_echoing_its_bytes(rig: Rig) -> None:
    companion = rig.companion("a")
    base = rig.base("17.0.9")
    rig.rules.push_raw(rule_set(rule(HOSTILE_NAME, [companion], [glob_of(base)])))
    rig.use(rig.rules.ref())

    result = rig.ocx.run("patch", "sync", check=False)

    assert result.returncode == 65, result.stderr
    report = json.loads(result.stdout)
    assert "error" not in report
    [row] = report["rule_sets"]
    assert row["status"] == "failed"
    assert row["message"]
    assert row["detail"] == "rule_set_invalid"
    for raw in RAW_BYTES:
        assert raw not in result.stdout + result.stderr, f"raw {raw!r} echoed"


def test_patch_test_fact_refuses_an_invalid_name(rig: Rig, tmp_path: Path) -> None:
    file = tmp_path / "rules.toml"
    file.write_text(rule_set())
    base = rig.base("17.0.9", install=False)

    for bad in ("BAD NAME=1", "x\x1b[31m=1"):
        result = rig.ocx.run(
            "patch", "test", "--base", base.fq, "--fact", bad, str(file), check=False
        )
        assert result.returncode == 64, (bad, result.stderr)
        assert "\x1b" not in result.stderr
