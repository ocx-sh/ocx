# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""What run.py hands every test module: it assigns each name before the first test is loaded."""

from pathlib import Path

CORPUS: Path
SPAWN_CASES: Path
OCX: str | None
FAKE_OCX: Path
SDK_DIR: Path
