"""`make_package` writes a `.bat`/`.exe` leaf only on a Windows host, for a target that host runs."""

import pytest

from src.helpers import _writes_windows_binary


@pytest.mark.parametrize("plat", ["wasip1/wasm", "linux/amd64", "darwin/arm64"])
def test_a_windows_host_keeps_the_leaf_name_of_a_foreign_target(plat: str):
    assert not _writes_windows_binary(plat, host="win32")


@pytest.mark.parametrize("plat", ["windows/amd64", "any"])
def test_a_windows_host_writes_a_windows_leaf_for_a_target_it_runs(plat: str):
    assert _writes_windows_binary(plat, host="win32")


@pytest.mark.parametrize("plat", ["windows/amd64", "any"])
def test_a_unix_host_never_does(plat: str):
    assert not _writes_windows_binary(plat, host="linux")
