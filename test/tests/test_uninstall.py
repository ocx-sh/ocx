import json
from pathlib import Path

import pytest

from src import (
    OcxRunner,
    PackageInfo,
    assert_not_exists,
    assert_symlink_exists,
    registry_dir,
)
from src.helpers import assert_identity_triple
from src.index_signing import assert_refused

pytestmark = pytest.mark.command("uninstall")


def test_uninstall_removes_candidate_symlink(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>; ocx uninstall <pkg>"""
    pkg = published_package
    ocx.json("package", "install", pkg.short)

    candidate = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "candidates"
        / pkg.tag
    )
    assert_symlink_exists(candidate)

    ocx.plain("package", "uninstall", pkg.short)
    assert_not_exists(candidate)


def test_uninstall_preserves_current_symlink(
    ocx: OcxRunner, published_two_versions: tuple[PackageInfo, PackageInfo]
):
    """ocx install -s <v1>; ocx install <v2>; ocx uninstall <v2>"""
    v1, v2 = published_two_versions
    ocx.json("package", "install", "-s", v1.short)
    ocx.json("package", "install", v2.short)

    ocx.plain("package", "uninstall", v2.short)

    current = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / v1.repo
        / "current"
    )
    assert_symlink_exists(current)


def test_uninstall_deselect_removes_both(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install -s <pkg>; ocx uninstall -d <pkg>"""
    pkg = published_package
    ocx.json("package", "install", "-s", pkg.short)

    ocx.plain("package", "uninstall", "-d", pkg.short)

    candidate = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "candidates"
        / pkg.tag
    )
    current = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "current"
    )
    assert_not_exists(candidate)
    assert_not_exists(current)


def test_uninstall_of_an_absent_package_reports_one_unchanged_row(
    ocx: OcxRunner, published_package: PackageInfo
):
    """A package that is not installed gives one `unchanged` row with the qualified identifier."""
    pkg = published_package
    report = ocx.json("package", "uninstall", pkg.short)
    assert report["items"] == [
        {"identifier": f"{ocx.registry}/{pkg.repo}:{pkg.tag}", "status": "unchanged"}
    ]


def test_uninstall_purge_reports_removed_then_purged(
    ocx: OcxRunner, published_package: PackageInfo
):
    """`--purge` adds a `purged` row for the object directory, same identifier."""
    pkg = published_package
    installed = ocx.json("package", "install", pkg.short)["items"][0]

    report = ocx.json("package", "uninstall", "--purge", pkg.short)
    identifier = f"{ocx.registry}/{pkg.repo}:{pkg.tag}"
    assert [(row["identifier"], row["status"]) for row in report["items"]] == [
        (identifier, "removed"),
        (identifier, "purged"),
    ]
    assert all(row["path"] for row in report["items"])
    for row in report["items"]:
        assert_identity_triple(row)
        assert row["digest"] == installed["digest"], row


def test_uninstall_reports_the_digest_the_candidate_pointed_at(
    ocx: OcxRunner, published_package: PackageInfo
):
    """The `removed` row pins the package the removed candidate resolved to."""
    pkg = published_package
    installed = ocx.json("package", "install", pkg.short)["items"][0]

    row = ocx.json("package", "uninstall", pkg.short)["items"][0]

    assert row["status"] == "removed", row
    assert row["identifier"] == f"{ocx.registry}/{pkg.repo}:{pkg.tag}", row
    assert_identity_triple(row)
    assert row["digest"] == installed["digest"], row


def test_uninstall_without_a_readable_digest_reports_the_identifier_alone(
    ocx: OcxRunner, published_package: PackageInfo
):
    """A package directory that lost its `digest` file is still unlinked; its row names the request and no pin."""
    pkg = published_package
    ocx.json("package", "install", pkg.short)
    package_root = Path(ocx.json("package", "which", pkg.short)["items"][0]["path"])
    digest_file = package_root / "digest"
    assert digest_file.is_file(), digest_file
    digest_file.unlink()

    row = ocx.json("package", "uninstall", pkg.short)["items"][0]

    assert row["status"] == "removed", row
    assert row["identifier"] == f"{ocx.registry}/{pkg.repo}:{pkg.tag}", row
    assert "pinned_identifier" not in row and "digest" not in row, row


@pytest.mark.parametrize("suffix", ["@{digest}", ":1.0.0@{digest}"])
def test_uninstall_refuses_a_digest_reference_with_a_usage_error(
    ocx: OcxRunner, unique_repo: str, suffix: str
):
    """A symlink-based command cannot take a digest: exit 64, `symlink_requires_tag`."""
    digest = "sha256:" + "ab" * 32
    reference = f"{unique_repo}{suffix.format(digest=digest)}"

    result = ocx.run("package", "uninstall", reference, check=False)

    assert_refused(result, 64, "symlink_requires_tag")
    assert json.loads(result.stdout)["error"]["kind"] == "usage_error", result.stdout
    # The refusal says what to type, not how the command works inside.
    message = json.loads(result.stdout)["error"]["message"]
    assert message.endswith("use a tag (repo:tag) instead"), message
    assert "symlink resolution" not in message, message
