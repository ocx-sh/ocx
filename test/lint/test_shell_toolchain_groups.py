"""Every live shell the matrix finds through the toolchain has its group declared in `ocx.toml`."""

from __future__ import annotations

import tomllib
from pathlib import Path

from src.shell_matrix import ARMS, TOOLCHAIN_GROUPS

ROOT = Path(__file__).resolve().parents[2]


def test_each_shell_group_declares_the_arms_binary() -> None:
    groups = tomllib.loads((ROOT / "ocx.toml").read_text())["group"]
    assert TOOLCHAIN_GROUPS, (
        "the matrix names no toolchain shell, so this checked nothing"
    )
    for shell, group in TOOLCHAIN_GROUPS.items():
        tools = groups[group]["tools"]
        assert ARMS[shell].binary in tools, (
            f"[group.{group}.tools] has no `{ARMS[shell].binary}` for the {shell} arm"
        )
