# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Every duration setting takes the same spellings and refuses a value the same way."""

from __future__ import annotations

from pathlib import Path

import pytest

from src.runner import OcxRunner

EXIT_USAGE = 64
EXIT_CONFIG = 78
PAGE = "https://ocx.sh/docs/reference/value-formats/#duration"


@pytest.mark.parametrize(
    ("args", "value", "flag"),
    [
        (("config", "update", "--pause", "soon"), "soon", "--pause <DURATION>"),
        (
            ("index", "sign", "--registry", "ocx.sh", "--expires-in", "30", "site"),
            "30",
            "--expires-in <DURATION>",
        ),
    ],
)
def test_refused_duration_flag_quotes_the_value_and_names_the_page(
    ocx: OcxRunner, args: tuple[str, ...], value: str, flag: str
) -> None:
    result = ocx.plain(*args, check=False)

    assert result.returncode == EXIT_USAGE, result.stderr
    error, help_line = result.stderr.splitlines()[:2]
    assert error.startswith(f"error: invalid value '{value}' for '{flag}': "), error
    assert "write for example" in error, error
    assert help_line == f"help: {PAGE}"


@pytest.mark.parametrize("value", ["2 days", "1d 12h", "2.5 hrs"])
def test_spelled_duration_is_accepted_by_the_update_interval_variable(ocx: OcxRunner, value: str) -> None:
    result = ocx.plain("clean", "--dry-run", env_overrides={"OCX_UPDATE_CHECK_INTERVAL": value}, check=False)

    assert result.returncode == 0, result.stderr


def test_refused_update_interval_variable_exits_78_and_names_the_page(ocx: OcxRunner) -> None:
    result = ocx.plain("clean", "--dry-run", env_overrides={"OCX_UPDATE_CHECK_INTERVAL": "soon"}, check=False)

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert PAGE in result.stderr, result.stderr


def test_refused_managed_interval_exits_78_and_quotes_the_value(ocx: OcxRunner) -> None:
    config = Path(ocx.env["OCX_HOME"]) / "config.toml"
    config.write_text('[managed]\nsource = "127.0.0.1:1/corp/config:v1"\ninterval = "soon"\n')

    result = ocx.plain("config", "update", check=False)

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert "'soon'" in result.stderr, result.stderr
    assert PAGE in result.stderr, result.stderr
