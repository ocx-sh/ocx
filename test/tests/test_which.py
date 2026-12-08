from pathlib import Path

import pytest

from src import OcxRunner, PackageInfo, make_package, registry_dir

pytestmark = pytest.mark.command("which")

EXIT_USAGE = 64  # UsageError (sysexits EX_USAGE); ocx maps clap errors here


def test_find_returns_package_root(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>; ocx package which <pkg>"""
    pkg = published_package
    install_result = ocx.json("package", "install", pkg.short)["packages"]
    candidate = Path(install_result[pkg.short]["path"])

    find_result = ocx.json("package", "which", pkg.short)["paths"]
    # find (default) returns the package-store package root; the candidate
    # symlink also targets the package root, so resolving the symlink
    # yields the same path.
    find_path = Path(find_result[pkg.short]["path"])
    assert find_path == candidate.resolve()
    assert (find_path / "content").is_dir()
    assert (find_path / "metadata.json").is_file()


def test_find_candidate_returns_candidate_symlink(
    ocx: OcxRunner, published_package: PackageInfo
):
    """ocx install <pkg>; ocx package which --candidate <pkg>"""
    pkg = published_package
    ocx.json("package", "install", pkg.short)

    find_result = ocx.json("package", "which", "--candidate", pkg.short)["paths"]
    candidate = Path(find_result[pkg.short]["path"])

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

    find_result = ocx.json("package", "which", "--current", pkg.short)["paths"]
    current = Path(find_result[pkg.short]["path"])

    expected = (
        Path(ocx.env["OCX_HOME"])
        / "symlinks"
        / registry_dir(ocx.registry)
        / pkg.repo
        / "current"
    )
    assert current == expected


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

    find_result = ocx.json("package", "which", pkg.short)["paths"]
    find_path = Path(find_result[pkg.short]["path"])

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
