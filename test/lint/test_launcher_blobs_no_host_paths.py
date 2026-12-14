"""The committed launcher blobs carry no build host path.

Dependency sources compile from an absolute path under the cargo home, and
their panic locations land in the blob as strings. Without a path remap in
``shim:build`` every shipped launcher names the home directory of whoever cut
it. The needles are generic markers, never one user's name.
"""

from __future__ import annotations

from pathlib import Path

import pytest

SHIMS_DIR = Path(__file__).resolve().parents[2] / "crates" / "ocx_store" / "src" / "shims"

BLOB_COUNT = 6

HOST_PATH_MARKERS = (b"/home/", b"/root/", b"/Users/", b"\\Users\\", b".cargo/", b".rustup/", b"/tmp/")


def leaked_markers(data: bytes) -> list[bytes]:
    return [marker for marker in HOST_PATH_MARKERS if marker in data]


def test_committed_launcher_blobs_carry_no_build_host_path() -> None:
    blobs = sorted(SHIMS_DIR.glob("ocx-shim-*"))
    assert len(blobs) == BLOB_COUNT, f"expected {BLOB_COUNT} blobs under {SHIMS_DIR}, found {len(blobs)}"
    leaks = []
    for blob in blobs:
        data = blob.read_bytes()
        assert data, f"{blob.name} is empty"
        leaks += [f"{blob.name}: {m.decode()}" for m in leaked_markers(data)]
    assert not leaks, "build host path in launcher blob: " + "; ".join(leaks)


@pytest.mark.parametrize("marker", HOST_PATH_MARKERS, ids=lambda marker: marker.decode())
def test_scanner_reports_each_marker_planted_in_blob_bytes(marker: bytes) -> None:
    """The red half: bytes holding one marker are reported, bytes without any are not."""
    planted = b"\x7fELF\x00panic at " + marker + b"dep/src/lib.rs\x00"
    assert leaked_markers(planted) == [marker]
    assert leaked_markers(b"\x7fELF\x00panic at dep/src/lib.rs\x00") == []


def test_scanner_reports_a_build_directory_under_tmp() -> None:
    assert leaked_markers(b"panic at /tmp/cargo-build-x/dep/src/lib.rs") == [b"/tmp/"]
