# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Helpers the SDK test modules share: the fake-child client, its handshake and the POSIX skip.

Not a test module: run.py never lists it, and no test module imports another.
"""

import json
import sys
import tempfile
import unittest
from collections.abc import Mapping
from pathlib import Path

import harness  # registered by run.py
from ocx_sdk_golden import Ocx, contract

SKIP_WINDOWS = unittest.skipIf(
    sys.platform == "win32", "the fake child is a POSIX script; Windows has no fake-child harness yet"
)


def binary_json(commands: Mapping[str, int], reports: Mapping[str, int], errors: int) -> str:
    """Return the `ocx --format=json version` document of a binary at the given contract."""
    return json.dumps(
        {
            "schema_version": 2,
            "version": contract.MINIMUM_OCX,
            "contract": {"commands": dict(commands), "reports": dict(reports), "errors": errors},
        }
    )


def handshake() -> str:
    """Return the handshake of a binary at exactly the contract the SDK was generated for."""
    return binary_json(contract.COMMANDS, contract.REPORTS, contract.ERRORS)


def temp_directory(case: unittest.TestCase) -> Path:
    """Return a fresh directory that the test case removes."""
    directory = tempfile.TemporaryDirectory()
    case.addCleanup(directory.cleanup)
    return Path(directory.name)


def client(directory: Path) -> tuple[Ocx, Path]:
    """Return a client on the fake child at the SDK's own contract, and the file that logs every spawn."""
    log = directory / "spawns.log"
    ocx = Ocx(harness.FAKE_OCX).with_env("FAKE_HANDSHAKE", handshake()).with_env("FAKE_LOG", str(log))
    return ocx, log
