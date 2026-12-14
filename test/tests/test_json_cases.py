# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The cases table (`cases.toml`): every JSON-emitting leaf has a usage case, and the hermetic ones run.

The table is the input of `scripts/contract_lane.py samples`, which runs each case against the built
binary through the vendored sample lint. The leaves it cannot cover without a registry are the
residue in `known-case-findings.json`, a shrink-only ratchet.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import tomllib

from src.helpers import PROJECT_ROOT
from src.runner import ocx_command

LANE = PROJECT_ROOT / "crates" / "ocx_schema" / "contract" / "lane"
SURFACE = PROJECT_ROOT / "crates" / "ocx_schema" / "tests" / "golden" / "surface.json"
CASE_FLOOR = PROJECT_ROOT / "test" / "CASE_FLOOR"
JSON_MODES = ("report", "report_then_fail", "stream")


def _cases() -> list[dict]:
    return tomllib.loads((LANE / "cases.toml").read_text(encoding="utf-8"))["case"]


def _json_leaves() -> set[str]:
    """The leaves the case rule reads: a leaf command whose output mode prints a JSON document."""
    leaves: set[str] = set()
    stack = [json.loads(SURFACE.read_text(encoding="utf-8"))["root"]]
    while stack:
        node = stack.pop()
        stack.extend(node.get("commands", []))
        if not node.get("commands") and node.get("output_mode") in JSON_MODES:
            leaves.add(" ".join(node["path"]))
    return leaves


def test_every_json_leaf_has_a_usage_case() -> None:
    leaves = _json_leaves()
    assert len(leaves) >= 66, f"the surface reader found {len(leaves)} leaves; it stopped reading"
    usage = {c["command"] for c in _cases() if c["type"] == "usage"}
    assert usage == leaves, (
        f"missing usage case: {sorted(leaves - usage)}; names no leaf: {sorted(usage - leaves)}"
    )


def test_the_cases_run_clean_against_the_built_binary() -> None:
    binary = ocx_command().resolve()
    assert binary.exists(), f"ocx binary not found at {binary}"
    done = subprocess.run(
        [
            sys.executable,
            "-B",
            "-I",
            str(PROJECT_ROOT / "scripts" / "contract_lane.py"),
            "samples",
            "--bin",
            str(binary),
            "--golden",
            str(SURFACE.parent),
            "--lane",
            str(LANE),
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    assert done.returncode == 0, done.stdout + done.stderr
    ran = re.search(r"^cases run: (\d+)$", done.stdout, re.MULTILINE)
    assert ran, f"samples printed no case count: {done.stdout}"
    assert int(ran.group(1)) == len(_cases()), "samples ran a different number of cases than cases.toml holds"


def test_the_case_count_meets_the_floor() -> None:
    count = len(_cases())
    floor = int(CASE_FLOOR.read_text(encoding="utf-8").strip())
    assert count >= floor, f"cases.toml holds {count} cases; test/CASE_FLOOR is {floor}"
