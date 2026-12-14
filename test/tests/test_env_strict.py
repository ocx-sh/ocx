# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for strict `OCX_*` values: an invalid value of a closed-grammar
variable exits 78 naming the variable, never echoing the value."""

from __future__ import annotations

import pytest

from src.runner import OcxRunner

pytestmark = pytest.mark.command("about", "self_group/activate")

INVALID = [
    ("OCX_QUIET", "banana"),
    ("OCX_LAZY_MODE", "sometimes"),
    ("OCX_JOBS", "many-jobs"),
    ("OCX_TOOLCHAIN_PINNED", "maybe"),
    ("OCX_UPDATE_CHECK_INTERVAL", "someday"),
]


@pytest.mark.parametrize(("key", "value"), INVALID, ids=[k for k, _ in INVALID])
def test_an_invalid_closed_grammar_value_exits_78(ocx: OcxRunner, key: str, value: str) -> None:
    result = ocx.run("version", check=False, env_overrides={key: value})

    assert result.returncode == 78, result.stderr
    assert key in result.stderr
    assert "accepted: " in result.stderr, result.stderr
    assert value not in result.stdout + result.stderr


@pytest.mark.parametrize("key", ["OCX_LOG_LEVEL", "OCX_LOG_CONSOLE", "RUST_LOG"])
@pytest.mark.parametrize("argv", [("config", "why"), ("version",)], ids=["logging", "static_bypass"])
def test_an_invalid_log_filter_exits_78(ocx: OcxRunner, key: str, argv: tuple[str, ...]) -> None:
    value = "[[bad"
    result = ocx.run(*argv, check=False, env_overrides={key: value})

    assert result.returncode == 78, result.stderr
    assert key in result.stderr, result.stderr
    assert value not in result.stdout + result.stderr


@pytest.mark.parametrize(("key", "value"), INVALID, ids=[k for k, _ in INVALID])
def test_help_survives_an_invalid_value(ocx: OcxRunner, key: str, value: str) -> None:
    result = ocx.run("--help", check=False, env_overrides={key: value})

    assert result.returncode == 0, result.stderr


def test_an_empty_value_is_ignored(ocx: OcxRunner) -> None:
    assert ocx.run("version", check=False, env_overrides={"OCX_QUIET": ""}).returncode == 0


@pytest.mark.parametrize(
    ("key", "argv"),
    [("OCX_JOBS", ("config", "why")), ("OCX_NO_MODIFY_PATH", ("self", "setup", "--dry-run"))],
)
def test_an_empty_value_is_unset_for_the_reader_too(ocx: OcxRunner, key: str, argv: tuple[str, ...]) -> None:
    """The startup check passes an empty value, so the reader must treat it as unset, not warn about it."""
    result = ocx.run(*argv, check=False, env_overrides={key: ""})

    assert result.returncode == 0, result.stderr
    assert key not in result.stderr, result.stderr


def test_a_foreign_boolean_stays_lenient(ocx: OcxRunner) -> None:
    assert ocx.run("version", check=False, env_overrides={"CI": "maybe"}).returncode == 0


def test_an_upper_case_choice_is_accepted(ocx: OcxRunner) -> None:
    assert ocx.run("version", check=False, env_overrides={"OCX_LAZY_MODE": "ALWAYS"}).returncode == 0


def test_self_activate_refuses_an_invalid_value(ocx: OcxRunner) -> None:
    result = ocx.run("self", "activate", "--shell=bash", check=False, env_overrides={"OCX_QUIET": "banana"})

    assert result.returncode == 78, result.stderr
    assert "OCX_QUIET" in result.stderr
