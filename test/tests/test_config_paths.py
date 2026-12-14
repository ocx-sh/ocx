# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for the one path rule of a config file, through the binary.

In a config file a leading ``~`` expands to the home directory and a value that
is still relative resolves against the directory of the file that declares it.
The environment tier keeps its own rule: a relative ``OCX_TOOLCHAIN_DIR`` is
refused. A ``~user`` value, and a ``~`` with no home, is a configuration error.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from src.export_dir import blob_data_files
from src.helpers import write_home_config
from src.runner import OcxRunner, PackageInfo
from src.toolchain_fixtures import (
    bin_entries,
    expected_bin,
    locked_project,
    resolved_toolchain_home,
    run_in,
)

pytestmark = [
    pytest.mark.skipif(
        sys.platform == "win32",
        reason="the child's home is set through HOME; Windows reads USERPROFILE.",
    ),
    pytest.mark.command("self_group/setup", "shell_state", "package_pull", "pull"),
]

EXIT_SUCCESS = 0
EXIT_CONFIG = 78

# The install-layout path the bootstrap candidate lives at, relative to OCX_HOME.
_CANDIDATE_REL = (
    Path("symlinks") / "ocx.sh" / "ocx" / "cli" / "current" / "content" / "bin" / "ocx"
)


def _own_home(tmp_path: Path) -> Path:
    home = tmp_path / "home"
    home.mkdir()
    return home


def test_a_tilde_cache_dir_in_a_config_file_expands_to_the_home_directory(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
) -> None:
    """``[blobs] cache_dir = "~/blobs"`` is the home directory's ``blobs``,
    not ``<config dir>/~/blobs``.

    RED: anchor the value to the config file's directory without expanding the
    ``~`` first — the blobs land in ``$OCX_HOME/~/blobs`` and the home stays empty.
    """
    home = _own_home(tmp_path)
    config = write_home_config(ocx, '[blobs]\ncache_dir = "~/blobs"\n')

    result = ocx.run(
        "package",
        "pull",
        published_package.short,
        check=False,
        env_overrides={"HOME": str(home)},
    )

    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert blob_data_files(home / "blobs"), (
        f"the blobs must land in the home directory's blobs; {home} holds "
        f"{sorted(p.name for p in home.iterdir())}"
    )
    assert not (config.parent / "~").exists(), (
        "a literal `~` directory beside the config file"
    )


def test_a_relative_toolchain_dir_in_a_config_file_renders_under_that_files_directory(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``toolchain_dir = "tc"`` renders the toolchain tree under ``tc``
    beside the config file, and the containment checks still run on the result.

    RED: leave the relative value unanchored — the root is refused as relative
    and the pull exits 78.
    """
    project = locked_project(ocx, tmp_path, pull=False)
    config = write_home_config(ocx, 'toolchain_dir = "tc"\n')
    root = config.parent / "tc"
    root.mkdir(mode=0o755)
    # The containment check refuses a root whose nearest existing directory is
    # group or world writable, and the config directory is created with the umask.
    config.parent.chmod(0o700)

    home = resolved_toolchain_home(ocx, project.directory)
    assert root in home.parents, f"the toolchain home must lie under {root}; got {home}"

    result = run_in(ocx, project.directory, "pull", "-g", "all")
    assert result.returncode == EXIT_SUCCESS, result.stderr
    assert bin_entries(home) == expected_bin(project.default_binary), (
        f"the tree must render under {root}; it holds {bin_entries(home)}"
    )


def test_a_relative_ocx_toolchain_dir_is_still_refused_with_exit_78(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """The environment tier keeps its own rule: ``OCX_TOOLCHAIN_DIR=rel``
    is refused, with the slug ``toolchain_dir_relative``.

    The same relative value in a config file is anchored, so this is the control
    that tells the tiers apart.

    RED: anchor the environment value like a config value — the refusal goes away.
    """
    project = locked_project(ocx, tmp_path, pull=False)

    result = run_in(
        ocx,
        project.directory,
        "--format",
        "json",
        "shell",
        "state",
        env_extra={"OCX_TOOLCHAIN_DIR": "rel"},
    )

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert "OCX_TOOLCHAIN_DIR" in result.stderr, result.stderr
    assert "is the relative path" in result.stderr, result.stderr
    assert json.loads(result.stdout)["error"]["detail"] == "toolchain_dir_relative", (
        result.stdout
    )


def test_tilde_user_in_a_config_path_exits_78_and_names_key_and_file(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """``extra_ca_certs = "~bob/ca.pem"`` exits 78 and names the key and
    the file; the home directory is not guessed for another user.

    RED: treat ``~bob`` as a relative name — it is anchored under the config
    directory and the run no longer reports the key.
    """
    config = write_home_config(ocx, 'extra_ca_certs = "~bob/ca.pem"\n')

    result = ocx.run(
        "--offline",
        "about",
        format="json",
        check=False,
        env_overrides={"HOME": str(_own_home(tmp_path))},
    )

    assert result.returncode == EXIT_CONFIG, result.stderr
    assert json.loads(result.stdout)["error"]["detail"] == "config_path_unexpandable", (
        result.stdout
    )
    assert "extra_ca_certs" in result.stderr, result.stderr
    assert str(config) in result.stderr, result.stderr


def test_self_setup_never_writes_an_expanded_profiles_value_back_into_the_config_file(
    ocx: OcxRunner, tmp_path: Path
) -> None:
    """A config file that holds ``profiles = ["~/p"]`` still holds that line
    after a setup run that writes another key.

    The run must also have written ``hook = true``: a run that wrote nothing
    cannot pass.

    RED: make ``shell_writes`` return the loaded ``[shell] profiles`` as a path
    write — the line then holds the expanded home directory.
    """
    home = _own_home(tmp_path)
    candidate = Path(ocx.env["OCX_HOME"]) / _CANDIDATE_REL
    candidate.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ocx.binary, candidate)
    candidate.chmod(0o755)
    profiles_line = 'profiles = ["~/p"]'
    config = write_home_config(ocx, f"[shell]\n{profiles_line}\n")

    result = subprocess.run(
        [str(ocx.binary), "--format", "json", "--offline", "self", "setup", "--hook"],
        capture_output=True,
        text=True,
        env={**ocx.env, "HOME": str(home)},
        check=False,
    )

    assert result.returncode == EXIT_SUCCESS, result.stderr
    lines = config.read_text().splitlines()
    assert "hook = true" in lines, (
        f"the run must have written the other key; the file holds:\n{config.read_text()}"
    )
    assert profiles_line in lines, (
        f"the profiles line must stay byte-identical; the file holds:\n{config.read_text()}"
    )
