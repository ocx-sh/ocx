from pathlib import Path

import pytest

from src import (
    OcxRunner,
    PackageInfo,
    assert_dir_exists,
    assert_not_exists,
    assert_symlink_exists,
    current_platform,
    make_package,
    registry_dir,
)
from src.helpers import assert_identity_triple

pytestmark = pytest.mark.command("install")

_AMD64 = "linux/amd64"
_ARM64 = "linux/arm64"


@pytest.mark.smoke
def test_install_creates_candidate_symlink(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>"""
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


def test_install_creates_content_directory(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>"""
    pkg = published_package
    result = ocx.json("package", "install", pkg.short)["items"]
    content = Path(result[0]["path"])
    assert_dir_exists(content)


def test_install_select_creates_current_symlink(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install -s <pkg>"""
    pkg = published_package
    ocx.json("package", "install", "-s", pkg.short)

    current = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "current"
    )
    assert_symlink_exists(current)


def test_install_select_reports_current_path(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install -s <pkg> reports the current path, not the candidate.

    --select is the explicit opt-in to move the current pointer, so the
    reported path must surface `current`, the alias the user just set.
    """
    pkg = published_package
    result = ocx.json("package", "install", "-s", pkg.short)["items"]

    reported = Path(result[0]["path"])
    assert reported.name == "current"


def test_install_without_select_reports_candidate_path(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg> reports the tag-pinned candidate path."""
    pkg = published_package
    result = ocx.json("package", "install", pkg.short)["items"]

    reported = Path(result[0]["path"])
    assert reported.name == pkg.tag
    assert reported.parent.name == "candidates"


def test_install_cleans_temp_directory(ocx: OcxRunner, published_package: PackageInfo):
    """ocx install <pkg> should not leave temp directories behind."""
    pkg = published_package
    ocx.json("package", "install", pkg.short)

    temp_dir = Path(ocx.env["OCX_HOME"]) / "temp"
    if temp_dir.exists():
        leftover = list(temp_dir.iterdir())
        assert leftover == [], f"temp directory not cleaned up: {leftover}"


def test_install_foreign_platform_writes_no_candidate(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """Regression (issue #179): a foreign-platform install populates the object
    store but must NOT write the host's `candidates/{tag}` slot, and reports a
    null path.

    The fixture ships linux/amd64 + linux/arm64, so `amd64` is foreign to every
    non-amd64 host and `arm64` is foreign to an amd64 host — the assertion never
    depends on which arch runs it.
    """
    make_package(ocx, unique_repo, "3.28.0", tmp_path / "amd64", platform=_AMD64)
    make_package(ocx, unique_repo, "3.28.0", tmp_path / "arm64", platform=_ARM64)

    foreign = _AMD64 if current_platform() != _AMD64 else _ARM64
    ref = f"{ocx.registry}/{unique_repo}:3.28"

    installs = ocx.json("package", "install", f"--platform={foreign}", ref)["items"]
    assert len(installs) == 1, f"one identifier in, one entry out: {installs}"
    entry = installs[0]
    assert "path" not in entry, (
        f"foreign install must report no host symlink: {installs}"
    )

    candidate = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / unique_repo
        / "candidates"
        / "3.28"
    )
    assert_not_exists(candidate)


def test_install_without_select_preserves_current(
    ocx: OcxRunner, published_two_versions: tuple[PackageInfo, PackageInfo]
):
    """ocx install -s <v1>; ocx install <v2>"""
    v1, v2 = published_two_versions

    # Install v1 with select
    result_v1 = ocx.json("package", "install", "-s", v1.short)["items"]
    content_v1 = Path(result_v1[0]["path"])

    # Install v2 without select
    ocx.json("package", "install", v2.short)

    current = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / v1.repo
        / "current"
    )
    assert current.resolve() == content_v1.resolve()


def test_install_report_is_an_items_array(ocx: OcxRunner, published_package: PackageInfo):
    """The report is an ``items`` array, one identity-triple row per argument."""
    pkg = published_package
    report = ocx.json("package", "install", pkg.short)
    assert "packages" not in report
    items = report["items"]
    assert len(items) == 1, items
    row = items[0]
    assert row["identifier"] == pkg.fq
    assert_identity_triple(row)


def test_install_report_rows_follow_the_request_order_and_repeat_a_repeated_argument(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    # Repositories chosen so the request order differs from alphabetical order.
    late = make_package(ocx, f"{unique_repo}_z", "1.0.0", tmp_path)
    early = make_package(ocx, f"{unique_repo}_a", "1.0.0", tmp_path)

    request = [late, early, late]
    items = ocx.json("package", "install", *[p.short for p in request])["items"]

    assert [row["identifier"] for row in items] == [p.fq for p in request], items
    for row, pkg in zip(items, request):
        assert_identity_triple(row)
        assert pkg.repo in row["pinned_identifier"], row


def _short(digest: str) -> str:
    """The leading 32 hex characters, all a package directory name (`ab/<30 more>`) carries."""
    return digest.removeprefix("sha256:")[:32]


def _candidate_targets(ocx: OcxRunner, repo: str) -> dict[str, str]:
    """Candidate name -> the digest directory its link resolves to."""
    candidates = (
        Path(ocx.env["OCX_HOME"]) / "symlinks" / registry_dir(ocx.registry) / repo / "candidates"
    )
    return {link.name: link.resolve().parent.name + link.resolve().name for link in candidates.iterdir()}


def test_install_by_bare_digest_replaces_the_latest_candidate(
    ocx: OcxRunner, published_two_versions: tuple[PackageInfo, PackageInfo]
):
    """Records current behaviour: `repo@<digest>` without a tag writes the candidate `latest`,
    so it replaces an existing `latest` candidate that points at another version."""
    v1, v2 = published_two_versions
    digest_2 = ocx.json("package", "install", v2.repo)["items"][0]["digest"]
    digest_1 = ocx.json("package", "install", v1.short)["items"][0]["digest"]
    before = _candidate_targets(ocx, v1.repo)
    assert before["latest"] == _short(digest_2), before

    ocx.plain("package", "install", f"{v1.repo}@{digest_1}")

    after = _candidate_targets(ocx, v1.repo)
    assert after["latest"] == _short(digest_1), after


def test_install_by_tag_and_digest_does_not_compare_them(
    ocx: OcxRunner, published_two_versions: tuple[PackageInfo, PackageInfo]
):
    """Records current behaviour: `repo:<tag>@<digest>` writes `candidates/<tag>` and succeeds
    although the digest is not the one the tag names."""
    v1, v2 = published_two_versions
    digest_1 = ocx.json("package", "install", v1.short)["items"][0]["digest"]

    ocx.plain("package", "install", f"{v1.repo}:{v2.tag}@{digest_1}")

    targets = _candidate_targets(ocx, v1.repo)
    assert targets[v2.tag] == _short(digest_1), targets


def test_select_by_bare_digest_sets_current_and_leaves_the_candidates_alone(
    ocx: OcxRunner, published_two_versions: tuple[PackageInfo, PackageInfo]
):
    """Records current behaviour: `package select repo@<digest>` points `current` at that digest
    and writes no candidate, so an existing `latest` candidate keeps its target."""
    v1, v2 = published_two_versions
    digest_2 = ocx.json("package", "install", v2.repo)["items"][0]["digest"]
    digest_1 = ocx.json("package", "install", v1.short)["items"][0]["digest"]

    ocx.plain("package", "select", f"{v1.repo}@{digest_1}")

    targets = _candidate_targets(ocx, v1.repo)
    assert targets["latest"] == _short(digest_2), targets
    current = (
        Path(ocx.env["OCX_HOME"]) / "symlinks" / registry_dir(ocx.registry) / v1.repo / "current"
    ).resolve()
    assert current.parent.name + current.name == _short(digest_1)
