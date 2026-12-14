import json
from pathlib import Path

import pytest

from src import OcxRunner, PackageInfo, make_package, registry_dir
from src.helpers import assert_identity_triple
from src.index_signing import assert_refused

pytestmark = pytest.mark.command("which")

EXIT_USAGE = 64  # UsageError (sysexits EX_USAGE); ocx maps clap errors here


def test_find_returns_package_root(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>; ocx package which <pkg>"""
    pkg = published_package
    install_result = ocx.json("package", "install", pkg.short)["items"]
    candidate = Path(install_result[0]["path"])

    find_result = ocx.json("package", "which", pkg.short)["items"]
    # find (default) returns the package-store package root; the candidate
    # symlink also targets the package root, so resolving the symlink
    # yields the same path.
    find_path = Path(find_result[0]["path"])
    assert find_path == candidate.resolve()
    assert (find_path / "content").is_dir()
    assert (find_path / "metadata.json").is_file()


def test_find_candidate_returns_candidate_symlink(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>; ocx package which --candidate <pkg>"""
    pkg = published_package
    ocx.json("package", "install", pkg.short)

    find_result = ocx.json("package", "which", "--candidate", pkg.short)["items"]
    candidate = Path(find_result[0]["path"])

    expected = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "candidates"
        / pkg.tag
    )
    assert candidate == expected


def test_find_current_returns_current_symlink(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install -s <pkg>; ocx package which --current <pkg>"""
    pkg = published_package
    ocx.json("package", "install", "-s", pkg.short)

    find_result = ocx.json("package", "which", "--current", pkg.short)["items"]
    current = Path(find_result[0]["path"])

    expected = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "current"
    )
    assert current == expected


def test_find_current_ignores_the_tag_in_the_row_it_reports(
    ocx: OcxRunner, published_package: PackageInfo
):
    """`--current` names no tag: the row's identifier drops the request's tag and the pin follows it."""
    pkg = published_package
    installed = ocx.json("package", "install", "-s", pkg.short)["items"][0]

    row = ocx.json("package", "which", "--current", pkg.short)["items"][0]

    assert row["identifier"] == pkg.fq.rsplit(":", 1)[0], row
    assert_identity_triple(row)
    assert row["digest"] == installed["digest"], row
    assert row["pinned_identifier"] == f"{row['identifier']}@{installed['digest']}", row


def test_find_candidate_keeps_the_tag_in_the_row_it_reports(
    ocx: OcxRunner, published_package: PackageInfo
):
    pkg = published_package
    installed = ocx.json("package", "install", pkg.short)["items"][0]

    row = ocx.json("package", "which", "--candidate", pkg.short)["items"][0]

    assert row["identifier"] == pkg.fq, row
    assert_identity_triple(row)
    assert row["digest"] == installed["digest"], row
    assert row["pinned_identifier"] == f"{pkg.fq}@{installed['digest']}", row


def test_find_default_mode_pins_a_tag_request(
    ocx: OcxRunner, published_package: PackageInfo
):
    """The default mode knows the installed digest, so the row reports the pin for a `repo:tag` request."""
    pkg = published_package
    installed = ocx.json("package", "install", pkg.short)["items"][0]

    row = ocx.json("package", "which", pkg.short)["items"][0]

    assert row["identifier"] == pkg.fq, row
    assert_identity_triple(row)
    assert row["digest"] == installed["digest"], row
    assert row["pinned_identifier"] == f"{pkg.fq}@{installed['digest']}", row


def test_find_default_mode_pins_a_digest_request_without_the_digest_in_the_identifier(
    ocx: OcxRunner, published_package: PackageInfo
):
    """A digest the caller wrote is reported as the pin, not as part of `identifier`."""
    pkg = published_package
    installed = ocx.json("package", "install", pkg.short)["items"][0]

    row = ocx.json("package", "which", f"{pkg.repo}@{installed['digest']}")["items"][0]

    assert "@" not in row["identifier"], row
    assert_identity_triple(row)
    assert row["digest"] == installed["digest"], row


def test_find_fails_when_not_installed(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx package which <pkg>  (not installed, expects failure)"""
    pkg = published_package
    result = ocx.plain("package", "which", pkg.short, check=False)
    assert result.returncode != 0


def test_find_reports_a_variant_mismatch_as_not_found(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
):
    """A cached index offering only ``linux/arm64/v8`` has no build for a
    ``linux/arm64+libc.glibc`` request: ``which`` reports the plain not-found
    outcome (exit 79), not the platform-miss error ``install`` prints."""
    make_package(
        ocx, unique_repo, "1.0.0", tmp_path,
        platform="linux/arm64/v8", cascade=False,
    )
    short = f"{unique_repo}:1.0.0"
    # Caches the index so `which` resolves the tag offline and reaches the platform check.
    ocx.plain("package", "install", "-p", "linux/arm64/v8", short)

    result = ocx.plain("package", "which", "-p", "linux/arm64+libc.glibc", short, check=False)

    assert result.returncode == 79, result.stderr
    assert "no build for" not in result.stderr, result.stderr


def test_find_returns_package_path_not_layer(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx package which returns a path inside packages/, never inside layers/.

    With hardlink-based assembly (Plan 8c), packages/{P}/content/ is a real
    directory.  The path returned by `ocx package which` must therefore point under
    the packages/ subtree of OCX_HOME.

    This guards against regressions to the previous symlink-based assembly
    where `ocx package which` could return a path that, when resolved, pointed into
    layers/.
    """
    pkg = published_package
    ocx.json("package", "install", pkg.short)

    find_result = ocx.json("package", "which", pkg.short)["items"]
    find_path = Path(find_result[0]["path"])

    # `ocx package which` (without `--candidate`/`--current`) returns the raw
    # package-store package-root path directly — it is built from OCX_HOME
    # by path join, with no symlinks of its own.  `is_relative_to` is a
    # lexical prefix check, so we compare against OCX_HOME-derived paths
    # without any canonicalization: both sides inherit the same (possibly
    # non-canonical) OCX_HOME prefix.
    ocx_home = Path(ocx.env["OCX_HOME"])
    packages_root = ocx_home / "packages"
    layers_root = ocx_home / "layers"

    # Must be inside the packages/ tree
    assert find_path.is_relative_to(packages_root), (
        f"`ocx package which` returned {find_path}, which is outside packages/ "
        f"({packages_root}).  Expected the package root directory."
    )

    # Must NOT be inside the layers/ tree (regression guard for symlink assembly)
    assert not find_path.is_relative_to(layers_root), (
        f"`ocx package which` returned {find_path}, which is inside layers/ "
        f"({layers_root}).  With hardlink assembly, the package root must "
        f"live under packages/, not symlinked into layers/."
    )


def test_root_which_removed_exits_64(
    ocx: OcxRunner, published_package: PackageInfo
):
    """Root ``ocx which`` is removed — moved under ``ocx package which``.

    Invoking the old root form is a clap unknown-subcommand error; ocx maps
    all clap usage errors to exit 64 (EX_USAGE). Mirrors the removed-root
    contract for ``ocx install``/``exec``/etc.
    """
    pkg = published_package
    result = ocx.plain("which", pkg.short, check=False)

    assert result.returncode == EXIT_USAGE, (
        f"root `ocx which` must exit {EXIT_USAGE} (moved to `ocx package "
        f"which`); got {result.returncode}\nstderr:\n{result.stderr}"
    )
    assert "which" in result.stderr.lower() or "unrecognized" in result.stderr.lower(), (
        f"expected clap unrecognized-subcommand stderr; got:\n{result.stderr}"
    )


@pytest.mark.parametrize("flag", ["--candidate", "--current"])
@pytest.mark.parametrize("suffix", ["@{digest}", ":1.0.0@{digest}"])
def test_which_refuses_a_digest_reference_with_a_usage_error(
    ocx: OcxRunner, unique_repo: str, flag: str, suffix: str
):
    """A symlink-based lookup cannot take a digest: exit 64, `symlink_requires_tag`."""
    digest = "sha256:" + "ab" * 32
    reference = f"{unique_repo}{suffix.format(digest=digest)}"

    result = ocx.run("package", "which", flag, reference, check=False)

    assert_refused(result, 64, "symlink_requires_tag")
    assert json.loads(result.stdout)["error"]["kind"] == "usage_error", result.stdout
