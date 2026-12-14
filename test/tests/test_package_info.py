"""Tests for `ocx package description pull` — reading description metadata."""

from pathlib import Path
from uuid import uuid4

import pytest

from src import OcxRunner
from src.helpers import make_package

pytestmark = pytest.mark.command("package_description*")


def _push_description(
    ocx: OcxRunner,
    repo: str,
    tmp_path: Path,
    *,
    title: str = "Test Tool",
    description: str = "A test tool for testing",
    keywords: str = "test,tool",
    readme_text: str = "# Hello\n\nThis is a test README.\n",
    logo: bool = False,
) -> None:
    """Push a description to the given repo."""
    readme_path = tmp_path / "README.md"
    readme_path.write_text(readme_text)
    fq = f"{ocx.registry}/{repo}:1.0.0"

    args = [
        "package", "description", "push",
        "--readme", str(readme_path),
        "--title", title,
        "--description", description,
        "--keywords", keywords,
    ]

    if logo:
        # Create a tiny 1x1 PNG
        logo_path = tmp_path / "logo.png"
        # Minimal valid PNG (1x1 transparent pixel)
        logo_path.write_bytes(
            b"\x89PNG\r\n\x1a\n"
            b"\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01"
            b"\x08\x06\x00\x00\x00\x1f\x15\xc4\x89"
            b"\x00\x00\x00\nIDATx\x9cc\x00\x01\x00\x00\x05\x00\x01"
            b"\r\n\xb4\x00\x00\x00\x00IEND\xaeB`\x82"
        )
        args += ["--logo", str(logo_path)]

    args.append(fq)
    ocx.plain(*args)


def test_info_no_description(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """package description pull on a repo without __ocx.desc returns 'No description found'."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    result = ocx.plain("package", "description", "pull", pkg.fq)
    assert "No description found" in result.stdout


def test_info_with_description(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """package description pull returns title, description, keywords after describe push."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    _push_description(ocx, unique_repo, tmp_path, title="My Tool", description="A great tool", keywords="my,tool")

    result = ocx.plain("package", "description", "pull", pkg.fq)
    assert "Title:       My Tool" in result.stdout
    assert "Description: A great tool" in result.stdout
    assert "Keywords:    my,tool" in result.stdout


def test_info_json(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """package description pull --format json lists one row per package under `items`."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    _push_description(ocx, unique_repo, tmp_path, title="CMake", description="Build system", keywords="cmake,build")

    data = ocx.json("package", "description", "pull", pkg.fq)["items"][0]
    assert data["identifier"] == pkg.fq
    assert data["published"] is True
    assert data["title"] == "CMake"
    assert data["description"] == "Build system"
    assert data["keywords"] == "cmake,build"


def test_info_json_no_description(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """package description pull --format json reports an unpublished description as `published: false`."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    data = ocx.json("package", "description", "pull", pkg.fq)
    assert list(data.keys()) == ["schema_version", "items"]
    assert data["items"] == [{"identifier": pkg.fq, "published": False}]


def test_info_save_readme(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """--save-readme writes the README content to a file."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    readme_content = "# My Tool\n\nThis is the readme.\n"
    _push_description(ocx, unique_repo, tmp_path, readme_text=readme_content)

    save_path = tmp_path / "output" / "readme.md"
    ocx.plain("package", "description", "pull", "--save-readme", str(save_path), pkg.fq)
    assert save_path.exists()
    assert save_path.read_text() == readme_content


def test_info_save_readme_to_dir(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """--save-readme with a directory path uses README.md as default filename."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    readme_content = "# Dir Test\n"
    _push_description(ocx, unique_repo, tmp_path, readme_text=readme_content)

    out_dir = tmp_path / "outdir"
    out_dir.mkdir()
    ocx.plain("package", "description", "pull", "--save-readme", str(out_dir), pkg.fq)
    assert (out_dir / "README.md").exists()
    assert (out_dir / "README.md").read_text() == readme_content


def test_info_save_logo(ocx: OcxRunner, unique_repo: str, tmp_path: Path):
    """--save-logo writes the logo file."""
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    _push_description(ocx, unique_repo, tmp_path, logo=True)

    save_path = tmp_path / "output" / "my-logo.png"
    ocx.plain("package", "description", "pull", "--save-logo", str(save_path), pkg.fq)
    assert save_path.exists()
    # Should start with PNG magic bytes
    data = save_path.read_bytes()
    assert data[:4] == b"\x89PNG"


# ---------------------------------------------------------------------------
# Multi-package `info PKGS...` — pluralization.
# ---------------------------------------------------------------------------


def test_info_multiple_packages_json_keyed_object(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Multi-package ``package description pull A B`` returns an object keyed by each identifier."""
    a = make_package(ocx, f"t_{uuid4().hex[:8]}_info_multi_a", "1.0.0", tmp_path)
    b = make_package(ocx, f"t_{uuid4().hex[:8]}_info_multi_b", "1.0.0", tmp_path)
    _push_description(ocx, a.repo, tmp_path, title="Alpha")

    data = ocx.json("package", "description", "pull", a.fq, b.fq)["items"]

    assert [row["identifier"] for row in data] == [a.fq, b.fq]
    assert data[0]["title"] == "Alpha"
    assert data[1] == {"identifier": b.fq, "published": False}


def test_info_rejects_duplicate_references(ocx: OcxRunner) -> None:
    """Naming the same package twice is a usage error (exit 64).

    The keyed JSON object would otherwise emit a duplicate key for the
    repeated reference, so the duplicate is rejected before any fetch.
    """
    result = ocx.run(
        "package", "description", "pull", "dup-tool:1.0.0", "dup-tool:1.0.0", format=None, check=False
    )

    assert result.returncode == 64, f"expected usage error, got {result.returncode}: {result.stderr}"
    assert "duplicate" in result.stderr.lower()


def test_info_multiple_packages_plain_shows_header_per_package(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """Plain multi-package ``package description pull A B`` prints a ``== <id> ==`` header per package, in input order."""
    a = make_package(ocx, f"t_{uuid4().hex[:8]}_info_multi_plain_a", "1.0.0", tmp_path)
    b = make_package(ocx, f"t_{uuid4().hex[:8]}_info_multi_plain_b", "1.0.0", tmp_path)

    result = ocx.plain("package", "description", "pull", a.fq, b.fq)

    assert f"== {a.fq} ==" in result.stdout
    assert f"== {b.fq} ==" in result.stdout
    assert result.stdout.index(a.fq) < result.stdout.index(b.fq)


def test_info_save_readme_rejected_with_multiple_packages(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """--save-readme is rejected when more than one package is given (nonzero exit)."""
    a = make_package(ocx, f"t_{uuid4().hex[:8]}_info_save_readme_a", "1.0.0", tmp_path)
    b = make_package(ocx, f"t_{uuid4().hex[:8]}_info_save_readme_b", "1.0.0", tmp_path)

    result = ocx.run(
        "package", "description", "pull", "--save-readme", str(tmp_path / "out.md"), a.fq, b.fq,
        format=None, check=False,
    )

    assert result.returncode == 64, "must reject --save-readme with more than one package (usage error)"
    assert "--save-readme" in result.stderr


def test_info_save_logo_rejected_with_multiple_packages(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """--save-logo is rejected when more than one package is given (nonzero exit)."""
    a = make_package(ocx, f"t_{uuid4().hex[:8]}_info_save_logo_a", "1.0.0", tmp_path)
    b = make_package(ocx, f"t_{uuid4().hex[:8]}_info_save_logo_b", "1.0.0", tmp_path)

    result = ocx.run(
        "package", "description", "pull", "--save-logo", str(tmp_path / "out.png"), a.fq, b.fq,
        format=None, check=False,
    )

    assert result.returncode == 64, "must reject --save-logo with more than one package (usage error)"
    assert "--save-logo" in result.stderr
