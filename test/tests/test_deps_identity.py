"""Acceptance tests for the identity keys of the `package deps` reports."""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from src.helpers import dep_entry, make_package
from src.runner import OcxRunner

pytestmark = pytest.mark.command("deps")

PINNED = re.compile(r"@sha256:[0-9a-f]{64}$")


def _app_with_leaf(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    leaf = make_package(ocx, f"{unique_repo}_leaf", "1.0.0", tmp_path)
    dep = dep_entry(ocx, leaf, visibility="public")
    app = make_package(ocx, f"{unique_repo}_app", "1.0.0", tmp_path, dependencies=[dep])
    ocx.json("package", "install", "--select", app.short)
    return leaf, app


def _assert_triple(row: dict) -> None:
    assert "@sha256:" not in row["identifier"]
    assert PINNED.search(row["pinned_identifier"])
    assert row["digest"] == row["pinned_identifier"].rsplit("@", 1)[1]
    assert "package" not in row
    assert "pinned" not in row


def test_deps_tree_rows_carry_the_identity_triple(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    _, app = _app_with_leaf(ocx, unique_repo, tmp_path)
    root = ocx.json("package", "deps", app.short)["items"][0]
    _assert_triple(root)
    _assert_triple(root["dependencies"][0])


def test_deps_flat_rows_carry_the_identity_triple(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    _, app = _app_with_leaf(ocx, unique_repo, tmp_path)
    items = ocx.json("package", "deps", "--flat", app.short)["items"]
    assert len(items) == 2
    for row in items:
        _assert_triple(row)


def test_deps_why_is_a_list_root_of_identifier_lists(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    leaf, app = _app_with_leaf(ocx, unique_repo, tmp_path)
    result = ocx.json("package", "deps", "--why", leaf.fq, app.short)
    assert "paths" not in result
    (item,) = result["items"]
    ids = item["identifiers"]
    assert len(ids) == 2
    assert app.repo in ids[0] and leaf.repo in ids[1]
    assert all("@sha256:" not in i for i in ids)
