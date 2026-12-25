# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The media types page lists the media types a registry has to accept for OCX 0.7.0 and later.

Registries that check media types against a list refuse a push for a missing one, so an operator
copies this page. A new type in `ocx_oci` fails here until it is on the page or in `NOT_LISTED`.
"""

from __future__ import annotations

import re

from src.helpers import PROJECT_ROOT

_OCI = PROJECT_ROOT / "crates" / "ocx_oci" / "src"
SOURCES = (_OCI / "media_type.rs", _OCI / "referrer" / "media_types.rs")
PAGE = PROJECT_ROOT / "website" / "src" / "content" / "docs" / "reference" / "media-types.md"

# `media_type.rs` takes these two from the `oci-client` constants, so no literal names them there.
FROM_OCI_CLIENT = {
    "application/vnd.oci.image.index.v1+json",
    "application/vnd.oci.image.manifest.v1+json",
}
# Read only: OCX creates no artifact with these, so a registry need not accept them.
NOT_LISTED = {
    "application/vnd.docker.distribution.manifest.v2+json",
    "application/vnd.docker.distribution.manifest.list.v2+json",
    "application/vnd.dev.cosign.artifact.sig.v1+json",
    "application/vnd.dev.cosign.artifact.sbom.v1+json",
    "application/vnd.cyclonedx+xml",
    "text/spdx+json",
}
# 28 literals at the time of writing.
SOURCE_FLOOR = 20

_MEDIA_TYPE = r"(?:application|image|text)/[a-z0-9.+-]+"
_RUST_LITERAL = re.compile(rf'"({_MEDIA_TYPE})"')
_TABLE_CELL = re.compile(rf"^\| `({_MEDIA_TYPE})` \|", re.MULTILINE)


def source_types() -> set[str]:
    """Every media type literal above the test module of each source file."""
    found: set[str] = set()
    for path in SOURCES:
        code = path.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0]
        found |= set(_RUST_LITERAL.findall(code))
    return found


def test_the_source_reader_finds_the_types() -> None:
    types = source_types()
    assert len(types) >= SOURCE_FLOOR, f"read {len(types)} media types from {SOURCES}"
    assert "application/vnd.sh.ocx.package.v1" in types


def test_the_page_lists_exactly_the_types_a_registry_has_to_accept() -> None:
    listed = set(_TABLE_CELL.findall(PAGE.read_text(encoding="utf-8")))
    named = source_types() | FROM_OCI_CLIENT
    assert sorted(NOT_LISTED - named) == [], "in NOT_LISTED, no longer in the code"
    expected = named - NOT_LISTED
    assert sorted(expected - listed) == [], "in the code, neither on the page nor in NOT_LISTED"
    assert sorted(listed - expected) == [], "on the page, not in the code or in NOT_LISTED"
