# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for `ocx index list` with a package the index does not know."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from src import OcxRunner, PackageInfo, make_package
from src.index_signing import assert_refused

pytestmark = pytest.mark.command("index_list")


def test_unknown_package_exits_79_with_a_not_found_document(
    ocx: OcxRunner, unique_repo: str
) -> None:
    result = ocx.run(
        "--offline", "index", "list", f"ocx.sh/{unique_repo}/pkg", check=False
    )

    assert_refused(result, 79, "package_not_found")
    error = json.loads(result.stdout)["error"]
    assert error["kind"] == "not_found", result.stdout
    assert error["retryable"] is False, result.stdout


def test_unknown_package_exits_79_online_too(
    ocx: OcxRunner, unique_repo: str
) -> None:
    result = ocx.run("index", "list", f"ocx.sh/{unique_repo}/pkg", check=False)

    assert_refused(result, 79, "package_not_found")
    error = json.loads(result.stdout)["error"]
    assert error["kind"] == "not_found", result.stdout
    assert error["retryable"] is False, result.stdout


def test_unknown_package_with_platforms_exits_79(
    ocx: OcxRunner, unique_repo: str
) -> None:
    result = ocx.run(
        "--offline",
        "index",
        "list",
        "--platforms",
        f"ocx.sh/{unique_repo}/pkg",
        check=False,
    )

    assert_refused(result, 79, "package_not_found")


def test_a_tag_filter_with_no_match_stays_exit_0(
    ocx: OcxRunner, published_package: PackageInfo
) -> None:
    pkg = published_package
    ocx.plain("index", "update", pkg.short)

    report = ocx.json("index", "list", f"{pkg.short}:no-such-tag")

    assert report["items"][0]["tags"] == [], report


def test_rows_follow_request_order_and_a_repeated_argument_repeats_its_row(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    # Repositories chosen so the request order differs from alphabetical order.
    late = make_package(ocx, f"{unique_repo}_z", "1.0.0", tmp_path)
    early = make_package(ocx, f"{unique_repo}_a", "1.0.0", tmp_path)

    request = [late.short, early.short, late.short]
    report = ocx.json("index", "list", *request)

    names = [row["identifier"].split("/", 1)[1] for row in report["items"]]
    assert names == [late.short, early.short, late.short], report


def test_plain_output_names_the_package_as_the_caller_spelled_it(
    ocx: OcxRunner, published_package: PackageInfo
) -> None:
    pkg = published_package
    ocx.plain("index", "update", pkg.short)

    rows = [
        line.split()
        for line in ocx.plain("index", "list", pkg.repo).stdout.splitlines()
        if pkg.tag in line
    ]

    assert rows and all(row[0] == pkg.repo for row in rows), rows


def test_several_missing_packages_fail_once_naming_every_one_in_request_order(
    ocx: OcxRunner, unique_repo: str, published_package: PackageInfo
) -> None:
    pkg = published_package
    ocx.plain("index", "update", pkg.short)
    first = f"ocx.sh/{unique_repo}/zzz-missing"
    second = f"ocx.sh/{unique_repo}/aaa-missing"

    result = ocx.run(
        "--offline", "index", "list", first, pkg.short, second, check=False
    )

    assert_refused(result, 79, "package_not_found")
    document = json.loads(result.stdout)
    assert "items" not in document, result.stdout
    assert document["error"]["kind"] == "not_found", result.stdout
    message = document["error"]["message"]
    assert first in message and second in message, message
    assert message.index(first) < message.index(second), message
    assert pkg.short not in message, message


def test_several_missing_packages_print_no_row_in_plain_mode(
    ocx: OcxRunner, unique_repo: str, published_package: PackageInfo
) -> None:
    pkg = published_package
    ocx.plain("index", "update", pkg.short)
    names = [f"ocx.sh/{unique_repo}/one", f"ocx.sh/{unique_repo}/two"]

    result = ocx.plain(
        "--offline", "index", "list", names[0], pkg.short, names[1], check=False
    )

    assert result.returncode == 79, result.stderr
    assert result.stdout == "", result.stdout
    assert names[0] in result.stderr and names[1] in result.stderr, result.stderr


def test_a_repository_with_no_tags_never_enters_the_index(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Records current behaviour: a repository holding only a description has no tag to refresh, so
    `index update` exits 79 and `index list` answers like for an unknown package, not with an empty row."""
    readme = tmp_path / "README.md"
    readme.write_text("# widget\n\nDoes widget things.\n")
    ocx.plain(
        "package", "description", "push", "--readme", str(readme), f"{ocx.registry}/{unique_repo}"
    )
    update = ocx.run("index", "update", unique_repo, check=False)
    assert update.returncode == 79, update.stderr

    result = ocx.run("--offline", "index", "list", unique_repo, check=False)

    assert_refused(result, 79, "package_not_found")
