# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The persisted documents of this tree, held against the `v0.6.8` goldens.

`baseline/` holds only `cli`, `errors` and `reports`; the six persisted kinds (config,
project, project-lock, metadata, patch, execution-record) are compared here, two ways:
`schema_diff.py` against the tag (it rates a removal breaking for a strict reader only,
so its removed set holds `project`), and a walk of every `properties` map of both
goldens (a removal in any kind). Both sets equal the recorded removals.
Pre-tag lint: `task contract:rotate` after the v0.7.0 tag deletes this file.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import tomllib
from collections.abc import Callable
from pathlib import Path

import pytest

PROJECT_ROOT = Path(__file__).resolve().parents[2]
TAG = "v0.6.8"
FETCH_TAGS = "git fetch --no-tags origin '+refs/tags/v*:refs/tags/v*'"
GOLDEN_DIR = "crates/ocx_schema/tests/golden"
CONTRACT = PROJECT_ROOT / "crates/ocx_schema/contract/contract.toml"
SCHEMA_DIFF = PROJECT_ROOT / ".claude/skills/cli-json-reference/checks/schema_diff.py"
# golden file stem -> `document` value in contract.toml
KINDS = {
    "config": "config",
    "project": "project",
    "project-lock": "project_lock",
    "metadata": "metadata",
    "patch": "patch",
    "execution-record": "execution_record",
}
# The recorded removal: `[trust.sigstore]` is retired (the freeze record names it).
# The differ reports it for `project` only; the old `trust` property of `config` was
# `anyOf [$ref, null]`, which it does not walk.
RECORDED_REMOVALS = {("project.json", "/$defs/TrustConfig/properties/sigstore")}
_RETIRED_POINTERS = (
    "/$defs/SigstoreTrust/properties/fulcio_url",
    "/$defs/SigstoreTrust/properties/rekor_upload",
    "/$defs/SigstoreTrust/properties/rekor_url",
    "/$defs/SigstoreTrust/properties/trusted_root",
    "/$defs/SigstoreTrust/properties/trusted_root_json",
    "/$defs/TrustConfig/properties/sigstore",
)
RECORDED_PROPERTY_REMOVALS = {
    (f"{stem}.json", pointer)
    for stem in ("config", "project")
    for pointer in _RETIRED_POINTERS
}
# `properties` maps each golden holds at the tag, the least the walk must read.
MIN_PROPERTY_MAPS = {
    "config": 20,
    "project": 13,
    "project-lock": 3,
    "metadata": 11,
    "patch": 2,
    "execution-record": 16,
}
REMOVED_PROPERTY = re.compile(r"\bproperty \S+ removed\b")
# Set inside git hooks; they would point `git -C` at the outer repository.
_GIT_REDIRECTS = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
)


def _git(*args: str) -> subprocess.CompletedProcess[bytes]:
    env = {k: v for k, v in os.environ.items() if k not in _GIT_REDIRECTS}
    return subprocess.run(
        ["git", "-C", str(PROJECT_ROOT), *args],
        capture_output=True,
        env=env,
        check=False,
    )


def _require_tag() -> None:
    done = _git("rev-parse", "--verify", "--quiet", f"refs/tags/{TAG}^{{commit}}")
    if done.returncode != 0:
        pytest.fail(
            f"tag {TAG} is absent, so the persisted documents cannot be compared; "
            f"run `{FETCH_TAGS}` (add `--unshallow` on a shallow clone)"
        )


def _contract_rows() -> list[dict]:
    rows = tomllib.loads(CONTRACT.read_text(encoding="utf-8"))["schema"]
    wanted = set(KINDS.values())
    found = [r for r in rows if r["document"] in wanted]
    assert {r["document"] for r in found} == wanted, (
        "contract.toml lost a persisted kind"
    )
    return found


def _write_contract(directory: Path, rows: list[dict]) -> None:
    out = ["schema_version = 1\n"]
    for row in rows:
        out.append("\n[[schema]]\n")
        out += [
            f'{key} = "{Path(value).name if key == "path" else value}"\n'
            for key, value in row.items()
        ]
    (directory / "contract.toml").write_text("".join(out), encoding="utf-8")


def _tag_golden(stem: str) -> bytes:
    _require_tag()
    golden = f"{GOLDEN_DIR}/{stem}.json"
    shown = _git("show", f"refs/tags/{TAG}:{golden}")
    assert shown.returncode == 0, f"{golden} is absent at {TAG}"
    return shown.stdout


def _head_golden(stem: str, mutate: dict[str, Callable[[dict], None]] | None) -> dict:
    path = PROJECT_ROOT / GOLDEN_DIR / f"{stem}.json"
    document = json.loads(path.read_text(encoding="utf-8"))
    if mutate and stem in mutate:
        mutate[stem](document)
    return document


def _diff(work: Path, mutate: dict[str, Callable[[dict], None]] | None = None) -> dict:
    """Run schema_diff over head copies (optionally mutated) against the tag goldens."""
    head, base = work / "head", work / "base"
    head.mkdir()
    base.mkdir()
    rows = _contract_rows()
    for stem in KINDS:
        (base / f"{stem}.json").write_bytes(_tag_golden(stem))
        document = _head_golden(stem, mutate)
        (head / f"{stem}.json").write_text(json.dumps(document), encoding="utf-8")
    _write_contract(head, rows)
    _write_contract(base, rows)
    done = subprocess.run(
        [
            "python3",
            "-B",
            "-I",
            str(SCHEMA_DIFF),
            "--contract",
            str(head / "contract.toml"),
            "--baseline",
            str(base),
            "--format",
            "json",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    # Exit 1 is "findings"; the known differences of a release are the normal state.
    assert done.returncode in (0, 1), done.stderr
    return json.loads(done.stdout)


def _removed(report: dict) -> set[tuple[str, str]]:
    return {
        (Path(f["path"]).name, f["pointer"])
        for f in report["findings"]
        if REMOVED_PROPERTY.search(f["message"])
    }


def _walk_properties(node: object, pointer: str, found: set[str]) -> int:
    """Collect the pointer of every key of every `properties` map; return the map count."""
    maps = 0
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "properties" and isinstance(value, dict):
                maps += 1
                for name, sub in value.items():
                    escaped = name.replace("~", "~0").replace("/", "~1")
                    here = f"{pointer}/properties/{escaped}"
                    found.add(here)
                    maps += _walk_properties(sub, here, found)
            else:
                maps += _walk_properties(value, f"{pointer}/{key}", found)
    elif isinstance(node, list):
        for index, value in enumerate(node):
            maps += _walk_properties(value, f"{pointer}/{index}", found)
    return maps


def _property_removals(
    mutate: dict[str, Callable[[dict], None]] | None = None,
) -> tuple[set[tuple[str, str]], dict[str, tuple[int, int]]]:
    """Removed property pointers of all six kinds, and the maps read per kind (tag, head)."""
    removed: set[tuple[str, str]] = set()
    read: dict[str, tuple[int, int]] = {}
    for stem in KINDS:
        old: set[str] = set()
        new: set[str] = set()
        tag_maps = _walk_properties(json.loads(_tag_golden(stem)), "", old)
        head_maps = _walk_properties(_head_golden(stem, mutate), "", new)
        read[stem] = (tag_maps, head_maps)
        removed |= {(f"{stem}.json", pointer) for pointer in old - new}
    return removed, read


def test_only_the_recorded_removal_is_a_property_removal(tmp_path: Path) -> None:
    assert _removed(_diff(tmp_path)) == RECORDED_REMOVALS


def test_no_property_of_any_kind_is_removed_beyond_the_recorded_ones() -> None:
    assert _property_removals()[0] == RECORDED_PROPERTY_REMOVALS


def test_the_property_walk_reads_every_kind() -> None:
    # A walk that stopped descending would find no removal and look clean.
    read = _property_removals()[1]
    assert set(read) == set(MIN_PROPERTY_MAPS)
    for stem, (tag_maps, head_maps) in read.items():
        assert min(tag_maps, head_maps) >= MIN_PROPERTY_MAPS[stem], stem


def test_the_property_walk_descends_through_defs_and_arms() -> None:
    document = {
        "properties": {"a": {"properties": {"b": {}}}},
        "$defs": {"X": {"properties": {"c": {}, "d/e": {}}}},
        "anyOf": [{"properties": {"f": {}}}],
    }
    found: set[str] = set()
    assert _walk_properties(document, "", found) == 4
    assert found == {
        "/properties/a",
        "/properties/a/properties/b",
        "/$defs/X/properties/c",
        "/$defs/X/properties/d~1e",
        "/anyOf/0/properties/f",
    }


def test_the_run_reaches_all_six_kinds(tmp_path: Path) -> None:
    # A reader that stopped early would look clean: the run must name every document.
    notes = _diff(tmp_path)["notes"]
    reached = {
        m.group(1)
        for n in notes
        if n["type"] == "verdicts" and (m := re.search(r"document=(\S+)", n["message"]))
    }
    assert reached == set(KINDS.values())


# A tolerant document (`config`) and a strict one (`project`): the walk sees both.
@pytest.mark.parametrize(
    ("stem", "name"), [("config", "mirrors"), ("project", "tools")]
)
def test_a_property_deleted_from_a_head_golden_changes_the_walk_set(
    stem: str, name: str
) -> None:
    def drop(document: dict) -> None:
        del document["properties"][name]

    removed, _ = _property_removals({stem: drop})
    assert removed == RECORDED_PROPERTY_REMOVALS | {
        (f"{stem}.json", f"/properties/{name}")
    }


# The differ rates a removal as breaking only for a strict reader (`project`): the same
# deletion in a tolerant document (`config`, `metadata`, `patch`) never reaches its set.
def test_a_property_deleted_from_a_strict_head_golden_changes_the_differ_set(
    tmp_path: Path,
) -> None:
    def drop(document: dict) -> None:
        del document["properties"]["tools"]

    changed = _removed(_diff(tmp_path, {"project": drop}))
    assert changed == RECORDED_REMOVALS | {("project.json", "/properties/tools")}


def test_a_missing_tag_fails_with_the_fetch_hint(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(f"{__name__}.TAG", "v0.0.0-absent")
    with pytest.raises(pytest.fail.Exception, match="git fetch --no-tags origin"):
        _require_tag()
