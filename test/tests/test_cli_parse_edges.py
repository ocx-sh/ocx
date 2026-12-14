# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for the parse edges of the root command line."""
from __future__ import annotations

import json
import re

import pytest

from src.runner import OcxRunner

pytestmark = pytest.mark.command("version")


@pytest.mark.parametrize("flag", ["--version", "-V"])
def test_version_flag_prints_one_line(ocx: OcxRunner, flag: str) -> None:
    done = ocx.run(flag, format=None, check=False)
    assert done.returncode == 0, done.stderr
    assert done.stderr == ""
    lines = done.stdout.splitlines()
    assert len(lines) == 1
    assert re.match(r"^ocx \d+\.\d+\.\d+", lines[0])


def test_version_command_still_prints_the_bare_semver(ocx: OcxRunner) -> None:
    done = ocx.run("version", format=None, check=False)
    assert done.returncode == 0, done.stderr
    assert re.fullmatch(r"\d+\.\d+\.\d+\S*", done.stdout.strip())


BARE_GROUPS = [
    ["config"],
    ["index"],
    ["launcher"],
    ["package"],
    ["package", "cascade"],
    ["package", "description"],
    ["patch"],
    ["self"],
]


@pytest.mark.parametrize("words", BARE_GROUPS, ids=" ".join)
def test_a_bare_group_exits_64(ocx: OcxRunner, words: list[str]) -> None:
    done = ocx.run(*words, format=None, check=False)
    assert done.returncode == 64, done.stderr
    assert done.stdout == ""
    assert "Usage:" in done.stderr


def test_a_bare_group_under_json_prints_a_usage_document(ocx: OcxRunner) -> None:
    done = ocx.run("--format", "json", "package", format=None, check=False)
    assert done.returncode == 64, done.stderr
    document = json.loads(done.stdout)
    assert document["error"]["kind"] == "usage_error"
    assert document["error"]["detail"] == "invalid_command_line"
