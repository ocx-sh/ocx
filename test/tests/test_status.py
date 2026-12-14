# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for ``ocx status``.

``status`` reports what ``ocx.toml`` and ``ocx.lock`` say, with no resolution:
no registry, no platform selection, no package metadata. Its whole point is the
states that make every other project-tier command refuse to run — an absent
lock (78 elsewhere), a drifted one (65 elsewhere), an unparseable one — so each
of those is asserted to exit 0 here and carry the condition in the payload.

Exit codes per quality-rust-exit_codes.md:
    0  = Success (including "no lock", "stale lock", "unreadable lock")
    64 = UsageError (no ocx.toml in scope; a selector was passed)
"""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest

from src import conformance
from src.helpers import make_package
from src.runner import OcxRunner

pytestmark = pytest.mark.command("status")

EXIT_SUCCESS = 0
EXIT_USAGE = 64


def _run(ocx: OcxRunner, cwd: Path, *args: str) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        [str(ocx.binary), *args], cwd=cwd, capture_output=True, text=True, env=ocx.env, check=False
    )
    if "json" in args:
        conformance.observe(args, result.stdout, result.returncode)
    return result


def _status(ocx: OcxRunner, cwd: Path) -> dict:
    result = _run(ocx, cwd, "--format", "json", "status")
    assert result.returncode == EXIT_SUCCESS, (
        f"status must exit 0, got {result.returncode}\nstderr: {result.stderr}"
    )
    return json.loads(result.stdout)


def _project(ocx: OcxRunner, tmp_path: Path) -> Path:
    project = tmp_path / "project"
    project.mkdir()
    result = _run(ocx, project, "init")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    return project


def test_status_reports_drift_instead_of_refusing(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """A drifted lock exits 0 with ``current: "stale"`` — and names WHICH binding
    drifted, which the hash alone cannot.

    Every other project-tier command exits 65 here. Status is the one that has
    to answer.
    """
    pkg = make_package(ocx, unique_repo, "1.0.0", tmp_path)
    project = _project(ocx, tmp_path)
    assert _run(ocx, project, "add", "--no-pull", pkg.short).returncode == EXIT_SUCCESS

    # Declare a second binding without re-locking.
    config = project / "ocx.toml"
    config.write_text(
        config.read_text() + f'undeclared-in-lock = "{ocx.registry}/{unique_repo}:1.0.0"\n'
    )

    # A command that enforces the staleness gate refuses outright...
    stale = _run(ocx, project, "pull")
    assert stale.returncode == 65, (
        f"expected the staleness gate to fire for a sibling command, got {stale.returncode}"
    )

    # ...while status answers.
    data = _status(ocx, project)
    assert data["lock"]["current"] == "stale"
    assert data["lock"]["declaration_hash"] != data["lock"]["declaration_hash_expected"]

    tools = data["groups"]["default"]["tools"]
    assert "platform_digests" not in tools["undeclared-in-lock"], (
        "the binding added since the last lock is the one without platforms"
    )
    assert "platform_digests" in tools[unique_repo], "the already-locked sibling keeps its pins"


_TRUST_TYPO = (
    '\n[[trust.policy]]\nscope = "ghcr.io/acme/*"\nbuider = "ci"\n'
    'signers = [{ kind = "keyless", identity = "ci@acme.example", oidc_issuer = "https://iss.example" }]\n'
)
_TYPO_NOTICE = "unknown key `buider` in `trust.policy[0]`"


def test_status_warns_once_on_an_unknown_trust_key(ocx: OcxRunner, tmp_path: Path) -> None:
    """A misspelled trust key prints one stderr line; stdout and exit code match a correct file.

    Written green: the warning lands in the loader, so the guard here is that
    the report and the exit code do not move.
    """
    project = _project(ocx, tmp_path)
    config = project / "ocx.toml"
    clean = config.read_text()
    control = _run(ocx, project, "--format", "json", "status")

    config.write_text(clean + _TRUST_TYPO)
    typo = _run(ocx, project, "--format", "json", "status")
    config.write_text(clean + _TRUST_TYPO.replace("buider", "builder"))
    fixed = _run(ocx, project, "--format", "json", "status")

    assert typo.returncode == fixed.returncode == control.returncode == EXIT_SUCCESS, typo.stderr
    assert typo.stderr.count(_TYPO_NOTICE) == 1, typo.stderr
    assert _TYPO_NOTICE not in fixed.stderr
    assert typo.stdout == fixed.stdout


def test_exec_logs_an_unknown_trust_key_at_debug_and_prints_nothing(ocx: OcxRunner, tmp_path: Path) -> None:
    """On an environment-evaluation command the notice is a debug log, not a stderr line."""
    project = _project(ocx, tmp_path)
    config = project / "ocx.toml"
    config.write_text(config.read_text() + _TRUST_TYPO)
    # The lock run of the fixture may print the notice; it is not asserted.
    _run(ocx, project, "lock")
    child = ["--", sys.executable, "-c", "print('child-output')"]

    quiet = _run(ocx, project, "exec", *child)
    assert quiet.returncode == EXIT_SUCCESS, quiet.stderr
    assert quiet.stdout.strip() == "child-output"
    assert "unknown key" not in quiet.stderr, quiet.stderr

    loud = _run(ocx, project, "--log-level", "debug", "exec", *child)
    assert loud.returncode == EXIT_SUCCESS, loud.stderr
    assert _TYPO_NOTICE in loud.stderr, "the notice is a level decision, not a missing notice"
