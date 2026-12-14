# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""A managed config refuses a relative path key and names the key (exit 78, `managed_path_relative`).

A managed payload has no declaring file to anchor a relative path against, so the loader refuses
one instead of resolving it against the working directory.
"""

from __future__ import annotations

import json
from pathlib import Path

from src.helpers import push_managed_config, write_home_config
from src.runner import OcxRunner


def _adopt(ocx: OcxRunner, repo: str, payload: str, tmp_path: Path) -> None:
    """Publishes `payload` as the managed config and points the machine tier at it."""
    ref = f"{ocx.registry}/{repo}:v1"
    push_managed_config(ocx, repo, "v1", payload, tmp_path)
    write_home_config(ocx, f'[managed]\nsource = "{ref}"\nrequired = false\n')
    ocx.run("config", "update")


def _refused(ocx: OcxRunner, key: str, value: str) -> None:
    result = ocx.run("config", "why", check=False)

    assert result.returncode == 78, (result.stdout, result.stderr)
    error = json.loads(result.stdout)["error"]
    assert error["detail"] == "managed_path_relative", error
    assert key in error["message"] and value in error["message"], error


def test_a_managed_config_with_a_relative_records_dir_exits_78_naming_the_key(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    _adopt(ocx, unique_repo, '[records]\ndir = "rel/records"\n', tmp_path)

    _refused(ocx, "records.dir", "rel/records")


def test_a_managed_config_with_a_relative_shell_profile_exits_78_naming_the_key(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    _adopt(ocx, unique_repo, '[shell]\nprofiles = ["rel/profile"]\n', tmp_path)

    _refused(ocx, "shell.profiles", "rel/profile")


def test_a_managed_config_with_an_absolute_or_tilde_path_loads(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    abs_dir = tmp_path / "records"
    _adopt(
        ocx,
        unique_repo,
        f'[records]\ndir = "{abs_dir.as_posix()}"\n[shell]\nprofiles = ["~/.profile"]\n',
        tmp_path,
    )

    assert ocx.run("config", "why", check=False).returncode == 0
