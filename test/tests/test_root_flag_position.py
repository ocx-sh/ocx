# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The seven global flags parse after any subcommand; `--config`, `--log-level` and `--global` stay root-only."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from src.runner import OcxRunner
from src.toolchain_fixtures import run_in

pytestmark = pytest.mark.command("version", "about")

EXIT_SUCCESS = 0
EXIT_USAGE = 64


def test_global_flag_after_subcommand(ocx: OcxRunner, tmp_path: Path) -> None:
    """`ocx version --json` and `ocx --json version` are the same invocation (ev-global-flags)."""
    before = run_in(ocx, tmp_path, "--json", "version")
    after = run_in(ocx, tmp_path, "version", "--json")
    assert before.returncode == after.returncode == EXIT_SUCCESS, (before.stderr, after.stderr)
    assert json.loads(after.stdout) == json.loads(before.stdout)
    for flag in ("--offline", "--remote", "--frozen", "--quiet", "-q"):
        result = run_in(ocx, tmp_path, "version", flag)
        assert result.returncode == EXIT_SUCCESS, f"`ocx version {flag}`: {result.stderr}"
    colored = run_in(ocx, tmp_path, "version", "--color", "never")
    assert colored.returncode == EXIT_SUCCESS, colored.stderr


def test_last_format_flag_wins_within_one_position(ocx: OcxRunner, tmp_path: Path) -> None:
    result = run_in(ocx, tmp_path, "version", "--json", "--format", "plain")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert not result.stdout.lstrip().startswith("{"), result.stdout


def test_root_only_flags_after_subcommand_are_usage_errors(ocx: OcxRunner, tmp_path: Path) -> None:
    for args in (("about", "--config", "c.toml"), ("about", "--log-level", "debug"), ("about", "--global")):
        result = run_in(ocx, tmp_path, *args)
        assert result.returncode == EXIT_USAGE, f"`ocx {' '.join(args)}` must exit 64, got {result.returncode}"


def test_last_format_flag_wins_across_positions(ocx: OcxRunner, tmp_path: Path) -> None:
    """clap reconciles `--format` and `--json` per command level; the argument order decides across levels."""
    json_last = run_in(ocx, tmp_path, "--format", "plain", "about", "--json")
    assert json_last.returncode == EXIT_SUCCESS, json_last.stderr
    assert json.loads(json_last.stdout), json_last.stdout
    plain_last = run_in(ocx, tmp_path, "--json", "about", "--format", "plain")
    assert plain_last.returncode == EXIT_SUCCESS, plain_last.stderr
    assert not plain_last.stdout.lstrip().startswith("{"), plain_last.stdout


def test_frozen_with_remote_is_refused_in_any_position(ocx: OcxRunner, tmp_path: Path) -> None:
    for args in (("--frozen", "version", "--remote"), ("--remote", "version", "--frozen")):
        result = run_in(ocx, tmp_path, *args)
        assert result.returncode == EXIT_USAGE, f"`ocx {' '.join(args)}`: {result.returncode} {result.stderr}"
    document = run_in(ocx, tmp_path, "--json", "--frozen", "version", "--remote")
    assert document.returncode == EXIT_USAGE, document.stderr
    assert json.loads(document.stdout)["error"]["kind"] == "usage_error", document.stdout


def test_typed_frozen_with_ambient_remote_is_not_refused(ocx: OcxRunner, tmp_path: Path) -> None:
    result = run_in(ocx, tmp_path, "--frozen", "version", env_extra={"OCX_REMOTE": "1"})
    assert result.returncode == EXIT_SUCCESS, result.stderr
