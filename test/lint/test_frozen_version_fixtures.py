# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The fixtures of the files every later OCX must read are never edited.

The Rust tests beside them read each file with the current build, so a reader changed together with its
fixture would pass there. The recorded checksums fail that edit.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest

from src.helpers import PROJECT_ROOT

CHECKSUMS = Path(__file__).parent / "frozen_checksums"


@pytest.mark.parametrize("crate", ["ocx_project", "ocx_cli"])
def test_frozen_fixtures_match_their_recorded_checksums(crate: str) -> None:
    directory = PROJECT_ROOT / "crates" / crate / "tests" / "frozen"
    found = {
        path.relative_to(directory).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in sorted(directory.rglob("*"))
        if path.is_file()
    }
    assert found, f"read no fixture in {directory}"
    recorded = json.loads((CHECKSUMS / f"{crate}.json").read_text(encoding="utf-8"))
    assert found == recorded, "a fixture is never edited or removed; a new one gets its checksum recorded"
