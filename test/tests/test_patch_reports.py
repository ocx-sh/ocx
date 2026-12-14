# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The frozen wire keys of the `patch why`, `patch sync` and `patch freeze` reports."""

from __future__ import annotations

import json

import pytest

from src import chains
from src.documents import condition, rule, rule_set
from src.index_signing import KEY_PASSWORD, make_key, toml_inline
from tests.test_patch_rule_sets import (  # noqa: F401  (rig is a fixture)
    Rig,
    rig,
    version_cond,
)

pytestmark = pytest.mark.command("patch_sync", "patch_why", "patch_freeze")


def test_patch_why_json_uses_the_frozen_keys(rig: Rig) -> None:  # noqa: F811
    companion = rig.companion("a")
    rig.rules.push_raw(
        rule_set(
            rule("matched", [companion], [version_cond("17")]),
            rule("cannot", [companion], [condition("fact:site", "fuzzy", "x")]),
        )
    )
    base = rig.base("17.0.9")
    rig.use(rig.rules.ref())
    rig.sync()

    report = rig.why(base)

    for entry in (r for s in report["rule_sets"] for r in s["rules"]):
        assert entry["status"] and entry["message"]
        assert not {"outcome", "reason", "mark", "deciding"} & entry.keys()
    assert "variable" not in json.dumps(report)
    assert [item["key"] for item in report["items"]] == ["CMP_A"], report["items"]
    cannot = next(r for s in report["rule_sets"] for r in s["rules"] if r["name"] == "cannot")
    assert cannot["status"] == "cannot_evaluate", cannot
    assert cannot["deciding_condition"] == {"list": "when", "position": 0}, cannot
    assert cannot["detail"] == "unknown_kind", cannot


def test_patch_sync_rows_carry_signer_identities(rig: Rig, tmp_path) -> None:  # noqa: F811
    key = make_key(tmp_path / "signing")
    companion = rig.companion("a")
    rig.push(
        rule_set(rule("r", [companion], [version_cond("17")])),
        sign=["--sign", "--key", str(key.private)],
        env_overlay={"OCX_KEY_PASSWORD": KEY_PASSWORD},
    )
    rig.base("17.0.9")
    policy = (
        f'\n[[trust.policy]]\nscope = "{rig.ocx.registry}/{rig.rules.repo}"\n'
        f"signers = [{toml_inline({'kind': 'key', 'key': str(key.public)})}]\n"
    )
    chains.write_home_config(rig.ocx, chains.toml_sources([rig.rules.ref()]) + policy)

    row = json.loads(rig.sync().stdout)["rule_sets"][0]

    assert row["status"] == "pinned", row
    assert row["signer_identities"] and all(row["signer_identities"]), row
    assert not {"verified_by", "reason", "mark"} & row.keys()


def test_patch_sync_failed_rows_carry_message_and_detail(rig: Rig) -> None:  # noqa: F811
    rig.rules.push_raw("this is = [not a rule set")
    rig.use(rig.rules.ref())

    result = rig.sync(check=False)

    assert result.returncode == 65, result.stderr
    [row] = json.loads(result.stdout)["rule_sets"]
    assert row["status"] == "failed", row
    assert "not valid TOML" in row["message"], row
    assert row["detail"] == "rule_set_invalid", row
    assert not {"verified_by", "reason", "mark"} & row.keys()


def test_patch_freeze_uses_the_frozen_keys(rig: Rig) -> None:  # noqa: F811
    companion = rig.companion("a")
    rig.rules.push(rule_set(rule("r", [companion], [version_cond("17")])))
    rig.base("17.0.9")
    rig.use(rig.rules.ref())
    rig.sync()

    result = rig.ocx.run("--global", "patch", "freeze")
    report = json.loads(result.stdout)

    assert {"companion_count", "descriptor_count", "snapshot_version"} <= report.keys()
    assert not {"companions", "descriptors", "format_version"} & report.keys()
