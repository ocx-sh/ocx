# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Parity of `ocx vendor` output with what `ocx` itself computes (design § 4.1, § 4.2).

A vendored directory is a second description of an install: its environments,
its file tree and its launchers must equal the ones `ocx env`, the installed
`content/` and `ocx exec` give for the same selection. Every equality carries
its control: the same comparison shown failing on one deliberately bad input.
"""

from __future__ import annotations

import json
import os
import re
import shlex
import shutil
import stat
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from uuid import uuid4

import pytest
from jsonschema import Draft202012Validator

from src import chains, documents
from src.documents import condition, rule, rule_set
from src.helpers import make_package
from src.registry import clone_manifest_chain, fetch_platform_manifest_digest
from src.runner import OcxRunner, PackageInfo, current_platform, registry_dir
from src.toolchain_fixtures import remove_package_tree
from src.vendor_fixtures import (
    VENDOR_TOKEN,
    empty_dir_package,
    host_bins,
    links_package,
    publish_tree,
    stable_manifest,
    windows_only_package,
)

pytestmark = pytest.mark.command("vendor")

HOST = ("-p", current_platform())
posix_only = pytest.mark.skipif(
    sys.platform == "win32", reason="POSIX shell probe, modes and symlinks"
)
PATH_ENTRY = {
    "key": "PATH",
    "type": "path",
    "value": "${installPath}/bin",
    "visibility": "public",
}
GOLDEN_DIR = Path(__file__).resolve().parents[1] / "fixtures" / "vendor"

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _project(ocx: OcxRunner, root: Path, tools: dict[str, PackageInfo]) -> Path:
    """Write an `ocx.toml` declaring `tools`, lock it, return the project directory."""
    root.mkdir(parents=True)
    body = "[tools]\n" + "".join(
        f'{name} = "{pkg.fq}"\n' for name, pkg in tools.items()
    )
    (root / "ocx.toml").write_text(body, encoding="utf-8")
    _ocx(ocx, root, "lock", "--no-pull")
    return root


def _ocx(
    ocx: OcxRunner,
    cwd: Path,
    *args: str,
    env: dict[str, str] | None = None,
    json_format: bool = True,
) -> subprocess.CompletedProcess[str]:
    argv = [str(ocx.binary), *(["--format", "json"] if json_format else []), *args]
    result = subprocess.run(
        argv,
        cwd=cwd,
        capture_output=True,
        encoding="utf-8",
        env={**ocx.env, **(env or {})},
        stdin=subprocess.DEVNULL,
        check=False,
    )
    if result.returncode != 0:
        raise AssertionError(
            f"{shlex.join(args)} failed (rc={result.returncode})\nstderr: {result.stderr.strip()}"
        )
    return result


def _vendor(
    ocx: OcxRunner,
    project: Path,
    out: Path,
    *args: str,
    env: dict[str, str] | None = None,
) -> None:
    _ocx(ocx, project, "vendor", "-o", str(out), *args, env=env)


def _manifest(out: Path) -> dict[str, Any]:
    return json.loads((out / "manifest.json").read_text(encoding="utf-8"))


def _publish_probe(ocx: OcxRunner, repo: str, tmp_path: Path) -> PackageInfo:
    """A tool that prints argv then its environment, with a path, a list and a constant entry."""

    def build(root: Path) -> None:
        (root / "bin").mkdir()
        probe = root / "bin" / "probe"
        probe.write_text(
            '#!/bin/sh\nfor a in "$0" "$@"; do printf "arg=%s\\n" "$a"; done\necho ---\nenv\n',
            encoding="utf-8",
        )
        probe.chmod(0o755)

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {
            "env": [
                PATH_ENTRY,
                {
                    "key": "PROBE_LIST",
                    "type": "list",
                    "separator": ":",
                    "value": "from-package",
                    "visibility": "public",
                },
                {
                    "key": "PROBE_CONST",
                    "type": "constant",
                    "value": "${installPath}/share",
                    "visibility": "public",
                },
            ]
        },
    )


def _parse_probe(stdout: str) -> tuple[list[str], dict[str, str]]:
    head, sep, tail = stdout.partition("---\n")
    assert sep, f"probe output has no separator: {stdout!r}"
    args = [line.removeprefix("arg=") for line in head.splitlines()]
    env = dict(line.split("=", 1) for line in tail.splitlines() if "=" in line)
    return args, env


# Set by the probe's own shell, or by macOS for a process linked against CoreFoundation (`ocx exec`'s child
# is one; the sh launcher's is not), not by the launcher or `ocx exec`.
_SHELL_NOISE = {"_", "SHLVL", "OLDPWD", "__CF_USER_TEXT_ENCODING"}


def _tree(root: Path) -> dict[str, tuple[Any, ...]]:
    """Every node under `root`, symlinks not followed: kind, content or target, exec bit."""
    nodes: dict[str, tuple[Any, ...]] = {}
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root).as_posix()
        if path.is_symlink():
            nodes[rel] = ("link", os.readlink(path))
        elif path.is_dir():
            nodes[rel] = ("dir",)
        else:
            executable = (
                bool(path.stat().st_mode & stat.S_IXUSR)
                if sys.platform != "win32"
                else None
            )
            nodes[rel] = ("file", path.read_bytes(), executable)
    return nodes


def _tree_diff(installed: Path, vendored: Path, *, omit_links: bool) -> list[str]:
    expected = _tree(installed)
    if omit_links:
        expected = {rel: node for rel, node in expected.items() if node[0] != "link"}
    actual = _tree(vendored)
    problems = [f"missing {rel}" for rel in expected.keys() - actual.keys()]
    problems += [f"extra {rel}" for rel in actual.keys() - expected.keys()]
    problems += [
        f"differs {rel}"
        for rel in expected.keys() & actual.keys()
        if expected[rel] != actual[rel]
    ]
    return sorted(problems)


def _vendor_package(manifest: dict[str, Any], index: int = 0) -> dict[str, Any]:
    return manifest["vendor"]["packages"][index]


def _installed_content(ocx: OcxRunner, manifest: dict[str, Any]) -> Path:
    """`content/` of an ordinary pull of the vendored package: vendoring installs nothing in the home."""
    package = manifest["packages"][0]
    _ocx(ocx, ocx.ocx_home, "package", "pull", *HOST, package["pinned_identifier"])
    algorithm, _, hex_part = package["digest"].partition(":")
    (content,) = (ocx.ocx_home / "packages").glob(
        f"*/{algorithm}/{hex_part[:2]}/{hex_part[2:32]}/content"
    )
    return content


# ---------------------------------------------------------------------------
# Patches never reach the manifest
# ---------------------------------------------------------------------------


def test_matching_patch_rule_leaves_manifest_byte_identical(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    companion = make_package(
        ocx,
        f"{unique_repo}_companion",
        "1.0.0",
        tmp_path / "companion",
        bins=[],
        env=[
            {
                "key": "PATCH_COMPANION",
                "type": "constant",
                "value": "present",
                "visibility": "public",
            }
        ],
        platform="any",
    )
    base = make_package(
        ocx, unique_repo, "1.0.0", tmp_path / "base", bins=host_bins(["tool"])
    )
    project = _project(ocx, tmp_path / "proj", {"tool": base})
    plain = tmp_path / "plain"
    _vendor(ocx, project, plain, *HOST)

    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nregistry = "{registry}/p{uuid4().hex[:12]}"\nrequired = true\n',
        encoding="utf-8",
    )
    descriptor = tmp_path / "descriptor.json"
    descriptor.write_text(
        json.dumps(
            {"version": 1, "rules": [{"match": "*", "packages": [companion.fq]}]}
        ),
        encoding="utf-8",
    )
    ocx.plain("patch", "push", "--legacy", str(descriptor), "--base", base.fq)

    # Control: the rule is live, so `ocx env` of the same project carries the companion variable.
    env_keys = {
        i["key"]
        for i in json.loads(_ocx(ocx, project, "env", "--pinned").stdout)["items"]
    }
    assert "PATCH_COMPANION" in env_keys, (
        "the patch rule must take effect under `ocx env`"
    )

    patched = tmp_path / "patched"
    _vendor(ocx, project, patched, *HOST)

    assert (patched / "manifest.json").read_bytes() == (
        plain / "manifest.json"
    ).read_bytes()


# ---------------------------------------------------------------------------
# Files and links equal the installed content
# ---------------------------------------------------------------------------


def test_vendored_tree_equals_installed_content_with_empty_dir(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = empty_dir_package(ocx, unique_repo, tmp_path / "pkg")
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"

    _vendor(ocx, project, out, *HOST)

    manifest = _manifest(out)
    installed = _installed_content(ocx, manifest)
    vendored = out / _vendor_package(manifest)["content_dir"]
    assert (vendored / "share" / "empty").is_dir()
    assert list((vendored / "share" / "empty").iterdir()) == []
    assert len(_tree(installed)) >= 3, (
        "the installed tree must hold bin, tool, share and share/empty"
    )
    assert _tree_diff(installed, vendored, omit_links=False) == []

    tool = vendored / "bin" / "tool"
    tool.chmod(0o755)
    tool.write_bytes(tool.read_bytes()[:-1] + b"X")
    assert _tree_diff(installed, vendored, omit_links=False) == ["differs bin/tool"], (
        "one flipped byte must be reported"
    )


@posix_only
@pytest.mark.parametrize("mode", ["keep", "copy", "skip"])
def test_vendored_links_follow_link_mode(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, mode: str
) -> None:
    pkg = links_package(ocx, unique_repo, tmp_path / "pkg")
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"

    _vendor(ocx, project, out, *HOST, "--link-mode", mode)

    manifest = _manifest(out)
    package = _vendor_package(manifest)
    installed = _installed_content(ocx, manifest)
    vendored = out / package["content_dir"]
    installed_links = {
        rel for rel, node in _tree(installed).items() if node[0] == "link"
    }
    assert len(installed_links) == 3, (
        f"the fixture publishes three links: {installed_links}"
    )
    on_disk = _tree(vendored)
    links_on_disk = {rel for rel, node in on_disk.items() if node[0] == "link"}
    if mode == "keep":
        assert _tree_diff(installed, vendored, omit_links=False) == []
        assert links_on_disk == installed_links
    elif mode == "skip":
        assert _tree_diff(installed, vendored, omit_links=True) == []
        assert links_on_disk == set()
    else:
        assert links_on_disk == set()
        # What differs is exactly the copies standing where the links were, and what a copied directory holds.
        stray = [
            problem
            for problem in _tree_diff(installed, vendored, omit_links=True)
            if not any(
                problem.startswith((f"extra {rel}", f"extra {rel}/"))
                for rel in installed_links
            )
        ]
        assert stray == []
        # Each link became a copy of what it pointed at.
        for rel in installed_links:
            target = (installed / rel).resolve()
            copy = vendored / rel
            assert copy.exists() and not copy.is_symlink(), rel
            if target.is_file():
                assert copy.read_bytes() == target.read_bytes(), rel
            else:
                assert (copy / "data.txt").read_bytes() == (
                    target / "data.txt"
                ).read_bytes(), rel
    assert manifest["vendor"]["link_modes"] == {"symlink": mode, "hardlink": mode}
    # The manifest lists every link in every mode.
    listed = {
        link["path"].removeprefix(package["content_dir"] + "/")
        for link in package["symlinks"]
    }
    assert listed == installed_links


# ---------------------------------------------------------------------------
# The manifest validates against the generated schema
# ---------------------------------------------------------------------------


def _manifest_schema() -> dict[str, Any]:
    binary = os.environ.get("OCX_SCHEMA_BINARY")
    if binary:
        assert Path(binary).exists(), (
            f"OCX_SCHEMA_BINARY is set but names no file: {binary}"
        )
        result = subprocess.run(
            [binary, "vendor-manifest"],
            capture_output=True,
            encoding="utf-8",
            timeout=60,
            check=False,
        )
        assert result.returncode == 0, (
            f"ocx_schema vendor-manifest failed: {result.stderr}"
        )
        return json.loads(result.stdout)
    pytest.skip(
        "OCX_SCHEMA_BINARY is unset: only the Bazel acceptance targets name the schema binary"
    )


def test_real_manifest_validates_against_published_schema(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    schema = _manifest_schema()
    pkg = _publish_probe(ocx, unique_repo, tmp_path / "pkg")
    project = _project(ocx, tmp_path / "proj", {"probe": pkg})
    out = tmp_path / "out"
    _vendor(ocx, project, out, *HOST)
    manifest = _manifest(out)

    validator = Draft202012Validator(schema)
    assert list(validator.iter_errors(manifest)) == []

    broken = json.loads(json.dumps(manifest))
    del broken["schema_version"]
    assert list(validator.iter_errors(broken)), (
        "a manifest without schema_version must be rejected"
    )


# ---------------------------------------------------------------------------
# A `windows/amd64` manifest written here equals the golden
# ---------------------------------------------------------------------------

_HEX64 = re.compile(r"[0-9a-f]{64}")
_HEX16 = re.compile(r"(?<![0-9A-Za-z])p/[0-9a-f]{16}(?![0-9a-f])")


def _host_free(text: str, registry: str, repo: str) -> str:
    """The manifest text with the run's registry address, repository name and digests masked."""
    text = (
        text.replace(registry, "@REGISTRY@")
        .replace(registry_dir(registry), "@REGISTRY@")
        .replace(repo, "@REPO@")
        .replace(repo.upper(), "@REPO_UPPER@")
    )
    return _HEX16.sub("p/@HEX16@", _HEX64.sub("@DIGEST64@", text))


def test_windows_amd64_manifest_equals_golden(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    golden = GOLDEN_DIR / "windows_amd64.manifest.json"
    assert golden.exists(), (
        f"committed golden {golden} is missing (written by `ocx vendor -p windows/amd64`)"
    )
    pkg = windows_only_package(ocx, unique_repo, tmp_path / "pkg")
    project = _project(ocx, tmp_path / "proj", {"tool": pkg})
    out = tmp_path / "out"

    _vendor(ocx, project, out, "-p", "windows/amd64")

    actual = _host_free(
        json.dumps(stable_manifest(_manifest(out))), registry, unique_repo
    )
    expected = _host_free(golden.read_text(encoding="utf-8"), registry, unique_repo)
    assert json.loads(actual) == json.loads(expected)
    assert json.loads(actual)["platform"] == {"architecture": "amd64", "os": "windows"}


# ---------------------------------------------------------------------------
# Launcher parity helpers: every case runs `l/NAME` and `ocx exec -- NAME`
# ---------------------------------------------------------------------------

EXIT_DATA = 65
EXIT_CONFIG = 78


def _script(root: Path, rel: str, body: str) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
    path.chmod(0o755)


def _path_entry(rel: str) -> dict[str, str]:
    return {**PATH_ENTRY, "value": f"${{installPath}}/{rel}"}


def _run(
    ocx: OcxRunner, argv: list[str], cwd: Path, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        argv,
        cwd=cwd,
        capture_output=True,
        encoding="utf-8",
        env={**ocx.env, **(env or {})},
        stdin=subprocess.DEVNULL,
        check=False,
    )


def _exec(
    ocx: OcxRunner,
    project: Path,
    name: str,
    *args: str,
    env: dict[str, str] | None = None,
) -> subprocess.CompletedProcess[str]:
    return _run(ocx, [str(ocx.binary), "exec", "--", name, *args], project, env)


def _launcher(out: Path, name: str) -> Path:
    """`l/NAME` as the manifest names it."""
    manifest = _manifest(out)
    (row,) = [x for x in manifest["vendor"]["launchers"] if x["name"] == name]
    return out / row["launcher_path"]


def _entry_launcher(out: Path, name: str) -> Path:
    """`p/<HEX16>/e/NAME` of the one package that carries entry points."""
    manifest = _manifest(out)
    exe = ".exe" if manifest["platform"]["os"] == "windows" else ""
    (directory,) = [
        p["entrypoints_dir"]
        for p in manifest["vendor"]["packages"]
        if p.get("entrypoints_dir")
    ]
    return out / directory / f"{name}{exe}"


def _both(
    ocx: OcxRunner,
    project: Path,
    out: Path,
    name: str,
    *args: str,
    env: dict[str, str] | None = None,
) -> tuple[subprocess.CompletedProcess[str], subprocess.CompletedProcess[str]]:
    """The vendored launcher's run and `ocx exec`'s run of `NAME args`, same caller environment."""
    via_exec = _exec(ocx, project, name, *args, env=env)
    via_launcher = _run(ocx, [str(_launcher(out, name)), *args], project, env)
    return via_exec, via_launcher


def _same_outcome(
    via_exec: subprocess.CompletedProcess[str],
    via_launcher: subprocess.CompletedProcess[str],
) -> None:
    assert via_launcher.returncode == via_exec.returncode, (
        via_launcher.stderr,
        via_exec.stderr,
    )
    assert via_launcher.stdout == via_exec.stdout


def _vendored(
    ocx: OcxRunner, tmp_path: Path, tools: dict[str, PackageInfo]
) -> tuple[Path, Path]:
    project = _project(ocx, tmp_path / "proj", tools)
    out = tmp_path / "out"
    _vendor(ocx, project, out, *HOST)
    # Pull so the `ocx exec` runs the parity cases compare against print no first-pull notices.
    _ocx(ocx, project, "pull")
    return project, out


# ---------------------------------------------------------------------------
# Command lookup equals `ocx exec`
# ---------------------------------------------------------------------------


@posix_only
def test_binary_not_in_first_path_dir_runs_as_under_ocx_exec(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    def build(root: Path) -> None:
        (root / "bin1").mkdir()
        (root / "bin1" / "readme").write_text("not a tool\n", encoding="utf-8")
        _script(root, "bin2/tool", 'echo "tool-out $*"; exit 3')

    pkg = publish_tree(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "pkg",
        build,
        {
            "env": [_path_entry("bin1"), _path_entry("bin2")],
            "binaries": ["tool"],
        },
    )
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "tool", "--version")

    assert via_exec.stdout == "tool-out --version\n"
    assert via_exec.returncode == 3
    _same_outcome(via_exec, via_launcher)


@posix_only
def test_absent_name_exits_65_with_one_line_naming_it(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = make_package(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "pkg",
        bins=host_bins(["real"]),
        binaries=["real", "ghost"],
    )
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "ghost")

    assert via_exec.returncode == EXIT_DATA
    assert via_launcher.returncode == EXIT_DATA
    for result in (via_exec, via_launcher):
        lines = [x for x in result.stderr.splitlines() if x.strip()]
        assert len(lines) == 1 and "ghost" in lines[0], result.stderr
    # Control: the present name of the same package runs, so 65 is the lookup's verdict.
    assert _both(ocx, project, out, "real")[1].returncode == 0


windows_only = pytest.mark.skipif(
    sys.platform != "win32", reason="batch files and PATHEXT are Windows semantics"
)


def _write(root: Path, rel: str, text: str) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="")


@windows_only
def test_declared_batch_binary_runs_through_the_batch_path_as_under_ocx_exec(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    def build(root: Path) -> None:
        _write(root, "bin/tool.bat", "@echo batch-out %*\r\n")

    pkg = publish_tree(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "pkg",
        build,
        {"env": [_path_entry("bin")], "binaries": ["tool"]},
    )
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "tool", "x")

    assert "batch-out x" in via_exec.stdout
    _same_outcome(via_exec, via_launcher)


@windows_only
def test_package_pathext_decides_which_file_the_launcher_finds(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    def build(root: Path) -> None:
        _write(root, "bin/tool.bat", "@echo from-bat\r\n")
        _write(root, "bin/tool.cmd", "@echo from-cmd\r\n")

    pkg = publish_tree(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "pkg",
        build,
        {
            "env": [
                _path_entry("bin"),
                {
                    "key": "PATHEXT",
                    "type": "constant",
                    "value": ".CMD;.BAT",
                    "visibility": "public",
                },
            ],
            "binaries": ["tool"],
        },
    )
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "tool")

    # The Windows default order lists `.BAT` before `.CMD`: only the package value makes `.CMD` win.
    assert "from-cmd" in via_exec.stdout
    _same_outcome(via_exec, via_launcher)


def _host_command_package(ocx: OcxRunner, repo: str, tmp_path: Path) -> PackageInfo:
    """Entry points whose dispatch command is not in the package: `sh` (on the host) and one nowhere."""

    def build(root: Path) -> None:
        _script(root, "bin/other", "echo other")

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {
            "env": [_path_entry("bin")],
            "entrypoints": {
                "hostsh": {
                    "command": "sh",
                    "args": ["-c", 'echo "hostsh-ok $*"', "sh"],
                },
                "nohost": {"command": "ocx-no-such-host-program"},
            },
        },
    )


@posix_only
def test_entry_point_naming_a_host_program_finds_it_on_the_caller_path(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _host_command_package(ocx, unique_repo, tmp_path / "pkg")
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "hostsh", "a")

    assert via_exec.stdout == "hostsh-ok a\n", via_exec.stderr
    _same_outcome(via_exec, via_launcher)
    # `sh` is not in the package: removing the caller's `PATH` makes the lookup fail, as under `ocx exec`.
    bare = {"PATH": str(tmp_path)}
    missing_exec, missing_launcher = _both(ocx, project, out, "hostsh", "a", env=bare)
    # Neither side falls back to the OS lookup: both exit 65.
    assert missing_launcher.returncode == EXIT_DATA, missing_launcher.stderr
    assert missing_exec.returncode == EXIT_DATA, missing_exec.stderr
    # `sh` as its own word: a longer name such as `hostsh` does not satisfy the boundary match.
    assert re.search(r"\bsh\b", missing_launcher.stderr), missing_launcher.stderr


@posix_only
def test_entry_point_command_found_nowhere_exits_65_under_both(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _host_command_package(ocx, unique_repo, tmp_path / "pkg")
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "nohost")

    assert via_exec.returncode == EXIT_DATA, via_exec.stderr
    assert via_launcher.returncode == EXIT_DATA, via_launcher.stderr
    assert "ocx-no-such-host-program" in via_launcher.stderr
    assert "ocx-no-such-host-program" in via_exec.stderr


@posix_only
@pytest.mark.parametrize("command", ["./no/such/cmd", "/ocx-no-such-dir/cmd"])
def test_exec_path_naming_no_file_exits_65(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, command: str
) -> None:
    # An entry point names its command by slug, so only `ocx exec` can be given a path.
    pkg = _host_command_package(ocx, unique_repo, tmp_path / "pkg")
    project, _ = _vendored(ocx, tmp_path, {"tool": pkg})

    result = _exec(ocx, project, command)

    assert result.returncode == EXIT_DATA, result.stderr
    assert "cmd" in result.stderr, result.stderr


def _entry_probe_package(ocx: OcxRunner, repo: str, tmp_path: Path) -> PackageInfo:
    """`printpath` (entry point and binary, prints its `PATH`) and `looper` (an entry point with no `bin/looper`)."""

    def build(root: Path) -> None:
        _script(root, "bin/printpath", 'echo "$PATH"')

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {
            "env": [_path_entry("bin")],
            "binaries": ["printpath"],
            "entrypoints": {"printpath": {}, "looper": {}},
        },
    )


def _package_entry_dir(out: Path) -> str:
    (entry_dir,) = [
        p["entrypoints_dir"]
        for p in _manifest(out)["vendor"]["packages"]
        if p.get("entrypoints_dir")
    ]
    return entry_dir


@posix_only
def test_entrypoint_dir_on_launcher_path(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _entry_probe_package(ocx, unique_repo, tmp_path / "pkg")
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})
    entry_dir = out / _package_entry_dir(out)

    shown = _run(ocx, [str(_launcher(out, "printpath"))], project)

    assert shown.returncode == 0, shown.stderr
    assert str(entry_dir) in shown.stdout.strip().split(os.pathsep), shown.stdout
    # Control: the caller's own `PATH` alone never names it.
    assert str(entry_dir) not in ocx.env["PATH"].split(os.pathsep)


@posix_only
def test_entry_point_whose_command_is_its_own_name_exits_78(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _entry_probe_package(ocx, unique_repo, tmp_path / "pkg")
    project, out = _vendored(ocx, tmp_path, {"tool": pkg})

    # An `e/` record composes the package's private surface, so its own `e/` directory is not on the
    # composed `PATH`; it is the caller's `PATH` that leads the lookup back to the running launcher.
    looper = _entry_launcher(out, "looper")
    caller_path = os.pathsep.join([str(looper.parent), ocx.env["PATH"]])
    looped = _run(ocx, [str(looper)], project, {"PATH": caller_path})
    # Control: the entry point whose command exists in the package runs.
    works = _run(ocx, [str(_entry_launcher(out, "printpath"))], project)

    assert looped.returncode == EXIT_CONFIG, looped.stderr
    assert works.returncode == 0, works.stderr


# ---------------------------------------------------------------------------
# The child's environment equals `ocx exec`'s
# ---------------------------------------------------------------------------


def _env_probe_package(
    ocx: OcxRunner, repo: str, tmp_path: Path, extra_env: list[dict[str, str]]
) -> PackageInfo:
    """`probe` prints its environment, one `KEY=value` per line; `extra_env` are the package's own rows."""

    def build(root: Path) -> None:
        _script(root, "bin/probe", "env")

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {"env": [_path_entry("bin"), *extra_env], "binaries": ["probe"]},
    )


def _constant(key: str, value: str) -> dict[str, str]:
    return {"key": key, "type": "constant", "value": value, "visibility": "public"}


def _child_env(result: subprocess.CompletedProcess[str]) -> dict[str, str]:
    assert result.returncode == 0, result.stderr
    return dict(
        line.split("=", 1) for line in result.stdout.splitlines() if "=" in line
    )


@posix_only
def test_copied_vendor_directory_runs_as_under_ocx_exec(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _env_probe_package(
        ocx,
        unique_repo,
        tmp_path / "pkg",
        [_constant("PARITY_SHARE", "${installPath}/share")],
    )
    project, out = _vendored(ocx, tmp_path, {"probe": pkg})
    moved = tmp_path / "elsewhere" / "vendored"
    shutil.copytree(out, moved, symlinks=True)
    shutil.rmtree(out)

    via_exec = _exec(ocx, project, "probe")
    via_launcher = _run(ocx, [str(_launcher(moved, "probe"))], project)

    # Control: the original directory is gone, so only the copy can have served the launcher.
    assert not out.exists()
    child = _child_env(via_launcher)
    assert child["PARITY_SHARE"].startswith(str(moved)), child["PARITY_SHARE"]
    assert _child_env(via_exec)["PARITY_SHARE"] != child["PARITY_SHARE"]


@windows_only
def test_posix_install_path_value_has_forward_slashes_only_in_the_substituted_path(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    def build(root: Path) -> None:
        # A batch probe: the batch path is the one that substitutes `${installPath:posix}`, and `sh` is absent.
        _write(root, "bin/probe.bat", "@set\r\n")

    pkg = publish_tree(
        ocx,
        unique_repo,
        "1.0.0",
        tmp_path / "pkg",
        build,
        {
            "env": [
                _path_entry("bin"),
                _constant("PARITY_SHARE", "${installPath:posix}/share"),
            ],
            "binaries": ["probe"],
        },
    )
    project, out = _vendored(ocx, tmp_path, {"probe": pkg})
    moved = tmp_path / "elsewhere" / "vendored"
    shutil.copytree(out, moved)

    value = _child_env(_run(ocx, [str(_launcher(moved, "probe"))], project))[
        "PARITY_SHARE"
    ]

    assert value.endswith("/share"), value
    assert "\\" not in value, value


@posix_only
def test_dollar_escape_and_vendor_token_text_reach_the_tool_verbatim(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _env_probe_package(
        ocx,
        unique_repo,
        tmp_path / "pkg",
        [
            _constant("PARITY_ESCAPED", "$${HOME}"),
            _constant("PARITY_TOKEN", VENDOR_TOKEN),
        ],
    )
    project, out = _vendored(ocx, tmp_path, {"probe": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "probe")

    for result in (via_exec, via_launcher):
        child = _child_env(result)
        assert child["PARITY_ESCAPED"] == "${HOME}", child["PARITY_ESCAPED"]
        assert child["PARITY_TOKEN"] == VENDOR_TOKEN, child["PARITY_TOKEN"]


@posix_only
def test_caller_variable_is_visible_in_the_child_as_under_ocx_exec(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    pkg = _env_probe_package(ocx, unique_repo, tmp_path / "pkg", [])
    project, out = _vendored(ocx, tmp_path, {"probe": pkg})
    caller = {"PARITY_CALLER": "visible"}

    via_exec, via_launcher = _both(ocx, project, out, "probe", env=caller)

    assert _child_env(via_exec)["PARITY_CALLER"] == "visible"
    assert _child_env(via_launcher)["PARITY_CALLER"] == "visible"


_CALLER_CREDENTIALS = {
    "OCX_SIGNING_KEY": "parity-signing-key",
    "OCX_KEY_PASSWORD": "parity-key-password",
    "OCX_IDENTITY_TOKEN": "parity-identity-token",
    "OCX_TELEMETRY_HEADERS": "x-parity=header",
    "OCX_ANNOUNCE_GIT_TOKEN": "parity-git-token",
}


@posix_only
def test_caller_credential_variables_reach_the_child_as_under_ocx_exec(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """Every spawn path passes the caller's credential variables, with the caller's values."""
    pkg = _env_probe_package(ocx, unique_repo, tmp_path / "pkg", [])
    project, out = _vendored(ocx, tmp_path, {"probe": pkg})

    via_exec, via_launcher = _both(ocx, project, out, "probe", env=_CALLER_CREDENTIALS)

    for result in (via_exec, via_launcher):
        child = _child_env(result)
        for name, value in _CALLER_CREDENTIALS.items():
            assert child.get(name) == value, (name, result.stdout)


@posix_only
def test_vendored_launcher_passes_the_caller_binary_pin_and_no_env_state(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    """The launcher keeps a caller's `OCX_BINARY_PIN` and unsets a caller's `__OCX_ENV_STATE`."""
    pkg = _env_probe_package(ocx, unique_repo, tmp_path / "pkg", [])
    project, out = _vendored(ocx, tmp_path, {"probe": pkg})
    launcher = _launcher(out, "probe")
    base = {k: v for k, v in ocx.env.items() if k != "OCX_BINARY_PIN"}

    pinned = subprocess.run(
        [str(launcher)],
        cwd=project,
        capture_output=True,
        encoding="utf-8",
        env={**base, "OCX_BINARY_PIN": "/some/ocx", "__OCX_ENV_STATE": "caller-state"},
        stdin=subprocess.DEVNULL,
        check=False,
    )
    unpinned = subprocess.run(
        [str(launcher)],
        cwd=project,
        capture_output=True,
        encoding="utf-8",
        env=base,
        stdin=subprocess.DEVNULL,
        check=False,
    )

    child = _child_env(pinned)
    assert child.get("OCX_BINARY_PIN") == "/some/ocx", pinned.stdout
    assert "__OCX_ENV_STATE" not in child, pinned.stdout
    assert "OCX_BINARY_PIN" not in _child_env(unpinned), unpinned.stdout


# The patched vendor tree (`--vendor-patches`). World: a base with a launcher `probe`
# printing its environment, and a companion adding `PATCH_COMPANION=present` and
# `share/companion.txt`. The oracle of a launcher's baked environment is `ocx env --pinned`
# (project tier) or `ocx package env` (package tier) under the same configuration.

PATCHES_ON = "--vendor-patches"
COMPANION_KEY = "PATCH_COMPANION"
# A caller `PATH` with no `ocx` on it: a launcher that works under it needs none.
NO_OCX_ENV = {"PATH": "/usr/bin:/bin"}
EXIT_NOT_FOUND = 79
EXIT_OFFLINE = 81
EXIT_TEMPFAIL = 75


@dataclass
class _World:
    project: Path
    base: PackageInfo
    companion: PackageInfo


def _named_probe(
    ocx: OcxRunner, repo: str, tmp_path: Path, name: str = "probe"
) -> PackageInfo:
    """A package whose launcher `name` prints the environment it runs under."""

    def build(root: Path) -> None:
        _script(root, f"bin/{name}", "env")

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {"env": [_path_entry("bin")], "binaries": [name]},
    )


def _companion(
    ocx: OcxRunner,
    repo: str,
    tmp_path: Path,
    *,
    dependencies: list[dict[str, str]] | None = None,
    platform: str = "any",
    extra_env: list[dict[str, str]] | None = None,
    entrypoints: dict[str, dict[str, str]] | None = None,
) -> PackageInfo:
    """Public `PATCH_COMPANION=present`, one file under `share/`, optionally a dependency, entry points and more variables of its own."""

    def build(root: Path) -> None:
        (root / "share").mkdir()
        (root / "share" / "companion.txt").write_text("companion\n", encoding="utf-8")

    metadata: dict[str, Any] = {
        "env": [_constant(COMPANION_KEY, "present"), *(extra_env or [])]
    }
    if dependencies:
        metadata["dependencies"] = dependencies
    if entrypoints:
        metadata["entrypoints"] = entrypoints
    return publish_tree(
        ocx, repo, "1.0.0", tmp_path, build, metadata, platform=platform
    )


def _foreign_platform() -> str:
    return "linux/amd64" if current_platform() == "windows/amd64" else "windows/amd64"


def _patch_v1(
    ocx: OcxRunner,
    registry: str,
    tmp_path: Path,
    bases: list[PackageInfo],
    companions: list[PackageInfo],
) -> None:
    """A v1 `[patches]` tier whose descriptor gives each base every companion."""
    (ocx.ocx_home / "config.toml").write_text(
        f'[patches]\nregistry = "{registry}/p{uuid4().hex[:12]}"\nrequired = true\n',
        encoding="utf-8",
    )
    descriptor = tmp_path / "descriptor.json"
    descriptor.write_text(
        json.dumps(
            {
                "version": 1,
                "rules": [{"match": "*", "packages": [c.fq for c in companions]}],
            }
        ),
        encoding="utf-8",
    )
    for base in bases:
        ocx.plain("patch", "push", "--legacy", str(descriptor), "--base", base.fq)


def _world(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
    registry: str,
    *,
    companion: PackageInfo | None = None,
) -> _World:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = companion or _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    _patch_v1(ocx, registry, tmp_path, [base], [companion])
    return _World(project, base, companion)


def _vendor_raw(
    ocx: OcxRunner,
    cwd: Path,
    out: Path,
    *args: str,
    env: dict[str, str] | None = None,
    root: tuple[str, ...] = (),
    identifiers: tuple[str, ...] | None = None,
    platform: str | None = None,
) -> subprocess.CompletedProcess[str]:
    """`ocx vendor -o OUT` (project tier), or `ocx package vendor -o OUT IDS` when `identifiers` is given; never raises."""
    verb = ["vendor"] if identifiers is None else ["package", "vendor"]
    argv = [
        str(ocx.binary),
        "--format",
        "json",
        *root,
        *verb,
        "-o",
        str(out),
        "-p",
        platform or current_platform(),
        *args,
        *(identifiers or ()),
    ]
    return _run(ocx, argv, cwd, env)


def _vendor_json(
    ocx: OcxRunner, cwd: Path, out: Path, *args: str, **kwargs: Any
) -> dict[str, Any]:
    result = _vendor_raw(ocx, cwd, out, *args, **kwargs)
    assert result.returncode == 0, (result.returncode, result.stdout, result.stderr)
    return json.loads(result.stdout)


def _row(manifest: dict[str, Any], pkg: PackageInfo) -> dict[str, Any]:
    """The `vendor.packages` row of `pkg`; exactly one."""
    (row,) = [
        r
        for r in manifest["vendor"]["packages"]
        if r["pinned_identifier"].startswith(f"{pkg.fq}@")
    ]
    return row


def _has_row(manifest: dict[str, Any], pkg: PackageInfo) -> bool:
    return any(
        r["pinned_identifier"].startswith(f"{pkg.fq}@")
        for r in manifest["vendor"]["packages"]
    )


def _vendor_form(ocx: OcxRunner, out: Path, text: str) -> str:
    """`text` with each store content dir as the vendored `<token>/p/<HEX16>/c` and the tree root as the token."""
    store = re.compile(
        re.escape(str(ocx.ocx_home))
        + r"/packages/[^/]+/[^/]+/([0-9a-f]{2})/([0-9a-f]{30})/content"
    )
    text = store.sub(lambda m: f"{VENDOR_TOKEN}/p/{(m[1] + m[2])[:16]}/c", text)
    return text.replace(str(out), VENDOR_TOKEN)


def _assert_env_equals_oracle(
    ocx: OcxRunner, out: Path, oracle: list[dict[str, Any]], child: dict[str, str]
) -> None:
    """Every non-reserved row `ocx` composes is in the launcher's child environment; a later path row leads, as under `ocx exec`."""
    rows = [i for i in oracle if not i["key"].startswith(("OCX_", "__OCX_"))]
    assert rows, "the oracle must compose rows"
    paths: dict[str, list[str]] = {}
    for item in rows:
        value = _vendor_form(ocx, out, item["value"])
        if item["kind"] == "path":
            paths.setdefault(item["key"], []).insert(0, value)
        else:
            assert _vendor_form(ocx, out, child[item["key"]]) == value, item["key"]
    for key, expected in paths.items():
        actual = _vendor_form(ocx, out, child[key]).split(os.pathsep)
        assert [e for e in actual if e in expected] == expected, (key, actual)


def _oracle_project(ocx: OcxRunner, project: Path) -> list[dict[str, Any]]:
    return json.loads(_ocx(ocx, project, "env", "--pinned").stdout)["items"]


def _oracle_package(ocx: OcxRunner, base: PackageInfo) -> list[dict[str, Any]]:
    return json.loads(_ocx(ocx, ocx.ocx_home, "package", "env", base.fq).stdout)[
        "items"
    ]


def _launch(
    ocx: OcxRunner, out: Path, project: Path, name: str = "probe"
) -> dict[str, str]:
    """The environment a vendored launcher gives its child, with no `ocx` on the caller's `PATH`."""
    return _child_env(_run(ocx, [str(_launcher(out, name))], project, NO_OCX_ENV))


def _slug(result: subprocess.CompletedProcess[str]) -> str:
    return json.loads(result.stdout)["error"]["detail"]


@posix_only
def test_vendor_patches_project_launcher_sees_the_patched_environment(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    oracle = _oracle_project(ocx, world.project)
    assert COMPANION_KEY in {i["key"] for i in oracle}, "control: the rule is live"
    out = tmp_path / "out"

    _vendor_json(ocx, world.project, out, PATCHES_ON)

    child = _launch(ocx, out, world.project)
    assert child[COMPANION_KEY] == "present"
    _assert_env_equals_oracle(ocx, out, oracle, child)
    companion_dir = out / _row(_manifest(out), world.companion)["content_dir"]
    assert (companion_dir / "share" / "companion.txt").read_text(
        encoding="utf-8"
    ) == "companion\n"


@posix_only
def test_vendor_patches_package_launcher_sees_the_patched_environment(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    oracle = _oracle_package(ocx, world.base)
    assert COMPANION_KEY in {i["key"] for i in oracle}, "control: the rule is live"
    out = tmp_path / "out"

    _vendor_json(ocx, ocx.ocx_home, out, PATCHES_ON, identifiers=(world.base.fq,))

    child = _launch(ocx, out, ocx.ocx_home)
    assert child[COMPANION_KEY] == "present"
    _assert_env_equals_oracle(ocx, out, oracle, child)
    companion_dir = out / _row(_manifest(out), world.companion)["content_dir"]
    assert (companion_dir / "share" / "companion.txt").is_file()


@posix_only
def test_vendor_patches_variable_opts_in_and_the_no_flag_overrides(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    plain, via_variable, overridden = (
        tmp_path / "plain",
        tmp_path / "via-variable",
        tmp_path / "overridden",
    )
    on = {"OCX_VENDOR_PATCHES": "1"}

    _vendor_json(ocx, world.project, plain)
    _vendor_json(ocx, world.project, via_variable, env=on)
    _vendor_json(ocx, world.project, overridden, "--no-vendor-patches", env=on)

    assert _launch(ocx, via_variable, world.project)[COMPANION_KEY] == "present"
    assert COMPANION_KEY not in _launch(ocx, overridden, world.project)
    assert _tree(overridden) == _tree(plain)
    assert _tree(via_variable) != _tree(plain), "control: the variable changed the tree"


@posix_only
def test_vendor_patches_manifest_lists_the_applied_companions(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    plain, patched = tmp_path / "plain", tmp_path / "patched"

    plain_report = _vendor_json(ocx, world.project, plain)
    patched_report = _vendor_json(ocx, world.project, patched, PATCHES_ON)

    before, after = _manifest(plain), _manifest(patched)
    companion_row = _row(after, world.companion)
    (patches,) = [r["patches"] for r in after["vendor"]["packages"] if r.get("patches")]
    (listed,) = patches
    assert listed["pinned_identifier"] == companion_row["pinned_identifier"]
    assert listed["digest"] == companion_row["digest"]
    assert listed["identifier"].endswith(f"/{world.companion.repo}:1.0.0")
    assert "patches" not in _row(after, world.companion)
    assert not _has_row(before, world.companion), "control: the plain tree lacks it"
    assert after["schema_version"] == before["schema_version"] == 1
    # The report side is the unpatched run's: the companion is a vendor row and nothing else.
    assert {k: v for k, v in after.items() if k != "vendor"} == {
        k: v for k, v in before.items() if k != "vendor"
    }
    kept = [
        {k: v for k, v in r.items() if k != "patches"}
        for r in after["vendor"]["packages"]
        if r is not companion_row
    ]
    assert kept == before["vendor"]["packages"]
    # `written_bytes` counts the bytes really written: the companion and its overlay rows add to it.
    assert patched_report["written_bytes"] > plain_report["written_bytes"]
    for report in (plain_report, patched_report):
        for key in ("output_path", "manifest_path", "written_bytes"):
            report.pop(key)
    assert patched_report == plain_report


@posix_only
def test_vendor_patches_places_a_shared_companion_once_and_lists_it_for_each_package(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    first = _named_probe(ocx, f"{unique_repo}_a", tmp_path / "a", "probe-a")
    second = _named_probe(ocx, f"{unique_repo}_b", tmp_path / "b", "probe-b")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"a": first, "b": second})
    _patch_v1(ocx, registry, tmp_path, [first, second], [companion])
    out = tmp_path / "out"

    _vendor_json(ocx, project, out, PATCHES_ON)

    manifest = _manifest(out)
    rows = manifest["vendor"]["packages"]
    assert len(rows) == 3, "two packages and the companion, placed once"
    assert len(list((out / "p").iterdir())) == 3
    for base in (first, second):
        (listed,) = _row(manifest, base)["patches"]
        assert (
            listed["pinned_identifier"]
            == _row(manifest, companion)["pinned_identifier"]
        )


@posix_only
def test_vendor_patches_writes_the_same_manifest_bytes_when_no_patch_applies(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    plain, opted_in = tmp_path / "plain", tmp_path / "opted-in"

    _vendor_json(ocx, project, plain)
    _vendor_json(ocx, project, opted_in, PATCHES_ON)

    assert (opted_in / "manifest.json").read_bytes() == (
        plain / "manifest.json"
    ).read_bytes()
    assert _tree(opted_in) == _tree(plain)


@posix_only
def test_vendor_patches_companion_dependency_binaries_reach_path_through_the_launcher(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    helper = _named_probe(
        ocx, f"{unique_repo}_helper", tmp_path / "helper", "helper-tool"
    )
    digest = fetch_platform_manifest_digest(ocx.registry, helper.repo, "1.0.0")
    companion = _companion(
        ocx,
        f"{unique_repo}_cmp",
        tmp_path / "cmp",
        dependencies=[{"identifier": f"{helper.fq}@{digest}", "visibility": "public"}],
        platform=current_platform(),  # an `any` bundle may not carry a digest-pinned dependency
    )
    world = _world(ocx, unique_repo, tmp_path, registry, companion=companion)
    oracle = _oracle_project(ocx, world.project)
    out = tmp_path / "out"

    _vendor_json(ocx, world.project, out, PATCHES_ON)

    manifest = _manifest(out)
    helper_dir = out / _row(manifest, helper)["content_dir"]
    assert (helper_dir / "bin" / "helper-tool").is_file()
    child = _launch(ocx, out, world.project)
    assert str(helper_dir / "bin") in child["PATH"].split(os.pathsep)
    _assert_env_equals_oracle(ocx, out, oracle, child)
    # The fold above, held against a real `ocx exec`: the companion's dependency leads the base on both.
    exec_path = _run(
        ocx,
        [str(ocx.binary), "exec", "--", "sh", "-c", 'printf %s "$PATH"'],
        world.project,
    ).stdout.split(os.pathsep)
    helper_value = [i["value"] for i in oracle if i["key"] == "PATH"][-1]
    base_link = next(
        e for e in exec_path if e.endswith("/links/default/probe/content/bin")
    )
    assert exec_path.index(helper_value) < exec_path.index(base_link), exec_path
    vendored = child["PATH"].split(os.pathsep)
    assert vendored.index(str(helper_dir / "bin")) < vendored.index(
        str(out / _row(manifest, world.base)["content_dir"] / "bin")
    )
    names = sorted(x["name"] for x in manifest["vendor"]["launchers"])
    assert names == ["probe"], (
        "a dependency's binary is a PATH row, never a new launcher"
    )
    assert all("helper-tool" not in p.name for p in (out / "l").iterdir())


@posix_only
def test_vendor_patches_leaves_out_a_project_package_with_no_patches(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    (world.project / "ocx.toml").write_text(
        f'[tools]\nprobe = "{world.base.fq}"\n\n[package."{world.base.fq}"]\nno-patches = true\n',
        encoding="utf-8",
    )
    _ocx(ocx, world.project, "lock", "--no-pull")
    assert COMPANION_KEY not in {
        i["key"] for i in _oracle_project(ocx, world.project)
    }, "control: `ocx env` honours the opt-out"
    assert COMPANION_KEY in {i["key"] for i in _oracle_package(ocx, world.base)}, (
        "control: the package tier reads no `ocx.toml`"
    )
    plain, opted_in, package_tier = (
        tmp_path / "plain",
        tmp_path / "opted-in",
        tmp_path / "package-tier",
    )

    _vendor_json(ocx, world.project, plain)
    _vendor_json(ocx, world.project, opted_in, PATCHES_ON)
    _vendor_json(
        ocx, ocx.ocx_home, package_tier, PATCHES_ON, identifiers=(world.base.fq,)
    )

    assert (opted_in / "manifest.json").read_bytes() == (
        plain / "manifest.json"
    ).read_bytes()
    assert COMPANION_KEY not in _launch(ocx, opted_in, world.project)
    assert COMPANION_KEY in _launch(ocx, package_tier, ocx.ocx_home)


@posix_only
def test_vendor_patches_keeps_the_launcher_set_and_gives_companions_no_entry_points(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    plain, patched = tmp_path / "plain", tmp_path / "patched"

    _vendor_json(ocx, world.project, plain)
    _vendor_json(ocx, world.project, patched, PATCHES_ON)

    assert sorted(p.name for p in (patched / "l").iterdir()) == sorted(
        p.name for p in (plain / "l").iterdir()
    )
    assert (
        _manifest(patched)["vendor"]["launchers"]
        == _manifest(plain)["vendor"]["launchers"]
    )
    companion_row = _row(_manifest(patched), world.companion)
    assert "entrypoints_dir" not in companion_row
    companion_dir = (patched / companion_row["content_dir"]).parent
    assert sorted(p.name for p in companion_dir.iterdir()) == ["c"], (
        "no `e/` for a companion"
    )


PRIVATE_KEY = "PATCH_PRIVATE"
OTHER_NAME_KEY = "PATCH_OTHER_NAME"


def _entry_base(ocx: OcxRunner, repo: str, tmp_path: Path) -> PackageInfo:
    """Entry point `epprobe` runs `inner`, which prints the environment it runs under."""

    def build(root: Path) -> None:
        _script(root, "bin/inner", "env")

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {
            "env": [_path_entry("bin")],
            "binaries": ["inner"],
            "entrypoints": {"epprobe": {"command": "inner"}},
        },
    )


@posix_only
def test_vendor_patches_entry_point_launcher_gets_the_overlay_its_installed_entry_point_gets(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    base = _entry_base(ocx, f"{unique_repo}_base", tmp_path / "base")
    private = {
        "key": PRIVATE_KEY,
        "type": "constant",
        "value": "private-present",
        "visibility": "private",
    }
    companion = _companion(
        ocx, f"{unique_repo}_cmp", tmp_path / "cmp", extra_env=[private]
    )
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    _patch_v1(ocx, registry, tmp_path, [base], [companion])
    out = tmp_path / "out"
    _vendor_json(ocx, project, out, PATCHES_ON)

    installed = _child_env(_exec(ocx, project, "epprobe"))
    vendored = _child_env(
        _run(ocx, [str(_entry_launcher(out, "epprobe"))], project, NO_OCX_ENV)
    )

    assert installed[PRIVATE_KEY] == "private-present", "control: the overlay is live"
    for key in (PRIVATE_KEY, COMPANION_KEY):
        assert vendored[key] == installed[key], key


def _depends_on(
    ocx: OcxRunner,
    repo: str,
    tmp_path: Path,
    dependency: str,
    digest: str,
    visibility: str = "public",
) -> PackageInfo:
    """A package with the one dependency `dependency` at `digest`."""

    def build(root: Path) -> None:
        _script(root, "bin/holder", "true")

    return publish_tree(
        ocx,
        repo,
        "1.0.0",
        tmp_path,
        build,
        {
            "env": [_path_entry("bin")],
            "binaries": ["holder"],
            "dependencies": [
                {"identifier": f"{dependency}@{digest}", "visibility": visibility}
            ],
        },
    )


@posix_only
@pytest.mark.parametrize("second_first", [False, True])
def test_vendor_patches_entry_point_matches_the_names_of_its_digest_as_the_installed_one_does(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, second_first: bool
) -> None:
    shared = _entry_base(ocx, f"{unique_repo}_shared", tmp_path / "shared")
    digest = fetch_platform_manifest_digest(ocx.registry, shared.repo, "1.0.0")
    other_repo = f"{unique_repo}_other"
    clone_manifest_chain(ocx.registry, shared.repo, other_repo, "1.0.0")
    ocx.plain("index", "update", other_repo)
    other_fq = f"{ocx.registry}/{other_repo}:1.0.0"
    # One digest under two repository names, the second behind a private edge.
    holder_a = _depends_on(ocx, f"{unique_repo}_a", tmp_path / "a", shared.fq, digest)
    holder_b = _depends_on(
        ocx, f"{unique_repo}_b", tmp_path / "b", other_fq, digest, "private"
    )
    on_shared = _companion(ocx, f"{unique_repo}_c1", tmp_path / "c1")
    on_other = _companion(
        ocx,
        f"{unique_repo}_c2",
        tmp_path / "c2",
        extra_env=[_constant(OTHER_NAME_KEY, "present")],
    )
    _publish_rules(
        ocx,
        unique_repo,
        tmp_path,
        rule(
            "shared-name",
            [on_shared.fq],
            [condition("package:identifier", "glob", f"*/{shared.repo}")],
        ),
        rule(
            "other-name",
            [on_other.fq],
            [condition("package:identifier", "glob", f"*/{other_repo}")],
        ),
    )
    tools = {"a": holder_a, "b": holder_b}
    if second_first:
        tools = {"b": holder_b, "a": holder_a}
    project = _project(ocx, tmp_path / "proj", tools)
    out = tmp_path / "out"
    _vendor_json(ocx, project, out, PATCHES_ON)

    installed = _child_env(_exec(ocx, project, "epprobe"))
    vendored = _child_env(
        _run(ocx, [str(_entry_launcher(out, "epprobe"))], project, NO_OCX_ENV)
    )

    assert installed[COMPANION_KEY] == "present", "control: the rule is live"
    for key in (COMPANION_KEY, OTHER_NAME_KEY):
        assert vendored.get(key) == installed.get(key), key


@posix_only
def test_vendor_patches_entry_points_of_a_companion_dependency_are_on_the_launcher_path(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    def build(root: Path) -> None:
        _script(root, "bin/depcmd", "echo from-dep")

    helper = publish_tree(
        ocx,
        f"{unique_repo}_helper",
        "1.0.0",
        tmp_path / "helper",
        build,
        {"env": [_path_entry("bin")], "entrypoints": {"depcmd": {}}},
    )
    digest = fetch_platform_manifest_digest(ocx.registry, helper.repo, "1.0.0")
    companion = _companion(
        ocx,
        f"{unique_repo}_cmp",
        tmp_path / "cmp",
        dependencies=[{"identifier": f"{helper.fq}@{digest}", "visibility": "public"}],
        platform=current_platform(),
        entrypoints={"ownep": {"command": "echo"}},
    )
    world = _world(ocx, unique_repo, tmp_path, registry, companion=companion)
    out = tmp_path / "out"
    assert _exec(ocx, world.project, "depcmd").stdout == "from-dep\n", (
        "control: `ocx exec` reaches the dependency's entry point"
    )

    _vendor_json(ocx, world.project, out, PATCHES_ON)

    manifest = _manifest(out)
    entry_dir = out / _row(manifest, helper)["entrypoints_dir"]
    assert str(entry_dir) in _launch(ocx, out, world.project)["PATH"].split(os.pathsep)
    reached = _run(ocx, [str(entry_dir / "depcmd")], world.project, NO_OCX_ENV)
    assert reached.stdout == "from-dep\n", reached.stderr
    companion_row = _row(manifest, world.companion)
    assert "entrypoints_dir" not in companion_row
    companion_dir = (out / companion_row["content_dir"]).parent
    assert sorted(p.name for p in companion_dir.iterdir()) == ["c"], "no `e/`"
    assert "ownep" not in {x["name"] for x in manifest["vendor"]["launchers"]}
    assert "ownep" not in {p.name for p in (out / "l").iterdir()}


@posix_only
def test_vendor_patches_unreachable_patch_registry_fails_an_optional_tier_and_leaves_the_target(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    (ocx.ocx_home / "config.toml").write_text(
        '[patches]\nregistry = "127.0.0.1:1/site"\nrequired = false\n', encoding="utf-8"
    )
    plain = _ocx(ocx, project, "env", "--pinned")
    assert plain.returncode == 0, (
        "control: an optional tier never fails the install lane"
    )
    out = tmp_path / "out"

    result = _vendor_raw(ocx, project, out, PATCHES_ON)

    assert result.returncode == EXIT_TEMPFAIL, (result.stdout, result.stderr)
    assert _slug(result) == "registry_transient"
    assert not out.exists(), "a failed run leaves no target behind"
    assert _vendor_raw(ocx, project, tmp_path / "off").returncode == 0, (
        "control: the same home vendors without the switch"
    )


@posix_only
def test_vendor_patches_leaves_the_tree_unpatched_without_the_managed_seed_that_synced_them(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    rules = _push_rules(ocx, unique_repo, tmp_path, _glob_rule("site", base, companion))
    seed = f"{ocx.registry}/{unique_repo}_seed:1.0.0"
    documents.push_config_v2(
        ocx, seed, f'[patches]\nsources = ["{rules}"]\n', tmp_path / "seed"
    )
    sync_env = {"OCX_MANAGED_CONFIG": seed, "OCX_NO_CONFIG_REFRESH": "1"}
    update = _run(ocx, [str(ocx.binary), "config", "update"], project, sync_env)
    assert update.returncode == 0, update.stderr

    def keys(env: dict[str, str]) -> set[str]:
        report = _ocx(ocx, project, "env", "--pinned", env=env)
        return {i["key"] for i in json.loads(report.stdout)["items"]}

    assert COMPANION_KEY in keys(sync_env), "control: the seed makes the rule live"
    out = tmp_path / "out"

    _vendor_json(ocx, project, out, PATCHES_ON)

    assert COMPANION_KEY not in keys({}), "`ocx env` sees no patch without the seed"
    assert COMPANION_KEY not in _launch(ocx, out, project)
    assert not _has_row(_manifest(out), companion)
    assert _tree(out) == _tree(_vendor_tree(ocx, project, tmp_path / "plain"))


def _vendor_tree(ocx: OcxRunner, project: Path, out: Path) -> Path:
    _vendor_json(ocx, project, out)
    return out


@posix_only
def test_vendor_patches_no_config_runs_unpatched_and_succeeds(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    plain, bare = tmp_path / "plain", tmp_path / "bare"
    _vendor_json(ocx, world.project, plain)

    _vendor_json(ocx, world.project, bare, PATCHES_ON, env={"OCX_NO_CONFIG": "1"})

    assert _tree(bare) == _tree(plain)
    assert COMPANION_KEY not in _launch(ocx, bare, world.project)
    patched = _vendor_json(ocx, world.project, tmp_path / "patched", PATCHES_ON)
    assert patched["written_bytes"] > 0
    assert _has_row(_manifest(tmp_path / "patched"), world.companion), (
        "control: without the variable the patch applies"
    )


@posix_only
def test_vendor_patches_active_patch_snapshot_decides_alone(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    frozen = _run(ocx, [str(ocx.binary), "patch", "freeze"], project)
    assert frozen.returncode == 0, frozen.stderr
    snapshot = project / "patches.snapshot.json"
    assert snapshot.is_file(), "setup: the freeze wrote an empty snapshot"
    _patch_v1(ocx, registry, tmp_path, [base], [companion])
    pinned = {"OCX_PATCH_SNAPSHOT": str(snapshot)}
    assert COMPANION_KEY in {i["key"] for i in _oracle_project(ocx, project)}, (
        "control: the live tier names the companion"
    )
    live, frozen_out = tmp_path / "live", tmp_path / "frozen"

    _vendor_json(ocx, project, live, PATCHES_ON)
    _vendor_json(ocx, project, frozen_out, PATCHES_ON, env=pinned)

    assert _has_row(_manifest(live), companion)
    assert not _has_row(_manifest(frozen_out), companion)
    assert COMPANION_KEY not in _launch(ocx, frozen_out, project)


@pytest.mark.requires_testing_build
@posix_only
def test_vendor_patches_system_required_patch_overrides_a_package_opt_out(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    system = tmp_path / "system-config.toml"
    home_config = ocx.ocx_home / "config.toml"
    system.write_text(home_config.read_text(encoding="utf-8"), encoding="utf-8")
    home_config.unlink()
    ocx.env["__OCX_TESTING_SYSTEM_CONFIG"] = str(system)
    (world.project / "ocx.toml").write_text(
        f'[tools]\nprobe = "{world.base.fq}"\n\n[package."{world.base.fq}"]\nno-patches = true\n',
        encoding="utf-8",
    )
    _ocx(ocx, world.project, "lock", "--no-pull")
    out = tmp_path / "out"

    # First, so no earlier command has installed the companion: the run itself must discover it.
    _vendor_json(ocx, world.project, out, PATCHES_ON)

    assert _launch(ocx, out, world.project)[COMPANION_KEY] == "present"
    assert _has_row(_manifest(out), world.companion)
    assert COMPANION_KEY in {i["key"] for i in _oracle_project(ocx, world.project)}, (
        "control: `ocx env` lets the system tier override the opt-out"
    )


def _launchers_form(ocx: OcxRunner, out: Path, text: str) -> str:
    """`_vendor_form`, with each installed `launchers/<G>` directory as the vendored `<token>/p/<HEX16>/e`."""
    installed = re.compile(
        re.escape(str(ocx.ocx_home))
        + r"/packages/[^/]+/[^/]+/([0-9a-f]{2})/([0-9a-f]{30})/launchers/[0-9a-f]+"
    )
    text = installed.sub(lambda m: f"{VENDOR_TOKEN}/p/{(m[1] + m[2])[:16]}/e", text)
    return _vendor_form(ocx, out, text)


@posix_only
def test_vendor_patches_path_order_with_a_dependency_entry_point_equals_ocx_exec(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    def build_helper(root: Path) -> None:
        (root / "share").mkdir()
        (root / "share" / "helper.txt").write_text("helper\n", encoding="utf-8")

    # No environment rows: the entry point is all this package contributes to `PATH`.
    helper = publish_tree(
        ocx,
        f"{unique_repo}_helper",
        "1.0.0",
        tmp_path / "helper",
        build_helper,
        {"entrypoints": {"shared": {"command": "echo"}}},
    )
    digest = fetch_platform_manifest_digest(ocx.registry, helper.repo, "1.0.0")

    def build_companion(root: Path) -> None:
        _script(root, "bin/shared", "echo from-companion")

    companion = publish_tree(
        ocx,
        f"{unique_repo}_cmp",
        "1.0.0",
        tmp_path / "cmp",
        build_companion,
        {
            "env": [_path_entry("bin"), _constant(COMPANION_KEY, "present")],
            "dependencies": [
                {"identifier": f"{helper.fq}@{digest}", "visibility": "public"}
            ],
        },
        platform=current_platform(),
    )

    def build_base(root: Path) -> None:
        _script(root, "bin/probe", "env\ncommand -v shared")

    base = publish_tree(
        ocx,
        f"{unique_repo}_base",
        "1.0.0",
        tmp_path / "base",
        build_base,
        {"env": [_path_entry("bin")], "binaries": ["probe"]},
    )
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    _patch_v1(ocx, registry, tmp_path, [base], [companion])
    out = tmp_path / "out"
    _vendor_json(ocx, project, out, PATCHES_ON)

    installed = _exec(ocx, project, "probe", env=NO_OCX_ENV)
    vendored = _run(ocx, [str(_launcher(out, "probe"))], project, NO_OCX_ENV)

    installed_env, vendored_env = _child_env(installed), _child_env(vendored)
    assert COMPANION_KEY in installed_env, "control: the rule is live"
    base_dir = f"{VENDOR_TOKEN}/{_row(_manifest(out), base)['content_dir']}"
    link = f"{project}/.ocx/toolchain/links/default/probe/content"
    installed_path = (
        _launchers_form(ocx, out, installed_env["PATH"])
        .replace(link, base_dir)
        .split(os.pathsep)
    )
    assert any(entry.endswith("/e") for entry in installed_path), (
        "control: the dependency's entry points are on `PATH`"
    )
    assert _vendor_form(ocx, out, vendored_env["PATH"]).split(os.pathsep) == (
        installed_path
    )
    assert installed.stdout.splitlines()[-1] != "", "control: `shared` resolves"
    assert _launchers_form(ocx, out, installed.stdout.splitlines()[-1]) == (
        _vendor_form(ocx, out, vendored.stdout.splitlines()[-1])
    )


@posix_only
def test_vendor_patches_offline_applies_a_companion_assembled_from_cached_layers(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    _ocx(ocx, world.project, "pull")
    store = ocx.ocx_home / "packages"
    held = {p for p in store.glob("*/*/*/*") if (p / "content").is_dir()}
    companion_dir = next(
        p for p in held if (p / "content" / "share" / "companion.txt").is_file()
    )
    remove_package_tree(companion_dir)  # the layer stays in `layers/`
    out = tmp_path / "out"

    result = _vendor_raw(ocx, world.project, out, PATCHES_ON, root=("--offline",))

    assert result.returncode == 0, (result.stdout, result.stderr)
    assert _launch(ocx, out, world.project)[COMPANION_KEY] == "present"


@posix_only
def test_vendor_patches_offline_applies_a_companion_that_is_in_the_store(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    _ocx(
        ocx, world.project, "pull"
    )  # the store now holds the base and, by the rule, the companion
    out = tmp_path / "out"

    _vendor_json(ocx, world.project, out, PATCHES_ON, root=("--offline",))

    assert _launch(ocx, out, world.project)[COMPANION_KEY] == "present"


# -- config.v2 rule sets -----------------------------------------------------

SCRIPT = "s.star"
FAILING_SCRIPT = 'def match(ctx):\n    fail("boom")\n'


def _glob_rule(
    name: str, base: PackageInfo, companion: PackageInfo, mode: str | None = None
) -> str:
    return rule(
        name,
        [companion.fq],
        [condition("package:identifier", "glob", f"*/{base.repo}")],
        mode=mode,
    )


def _script_rule(name: str, companion: PackageInfo, mode: str) -> str:
    return rule(
        name, [companion.fq], [condition(None, "script", script=SCRIPT)], mode=mode
    )


def _push_rules(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
    *rules: str,
    scripts: dict[str, str] | None = None,
) -> str:
    """Push a rule set; returns its reference."""
    ref = f"{ocx.registry}/{unique_repo}_rules:1.0.0"
    directory = tmp_path / "rule-set"
    directory.mkdir(parents=True)
    documents.push_rule_set(ocx, ref, rule_set(*rules), directory, scripts=scripts)
    return ref


def _publish_rules(
    ocx: OcxRunner,
    unique_repo: str,
    tmp_path: Path,
    *rules: str,
    scripts: dict[str, str] | None = None,
) -> str:
    """Push a rule set and point the `$OCX_HOME` tier at it; returns the reference."""
    ref = _push_rules(ocx, unique_repo, tmp_path, *rules, scripts=scripts)
    chains.write_facts(ocx, {}, [ref])
    return ref


def _assert_refused(
    ocx: OcxRunner,
    tmp_path: Path,
    cwd: Path,
    exit_code: int,
    slug: str,
    **kwargs: Any,
) -> None:
    """The opted-in run exits `exit_code` with the slug `slug`, into an absent and into an empty target."""
    for state in ("absent", "empty"):
        out = tmp_path / f"target-{state}"
        if state == "empty":
            out.mkdir()

        result = _vendor_raw(ocx, cwd, out, PATCHES_ON, **kwargs)

        assert result.returncode == exit_code, (state, result.stdout, result.stderr)
        assert _slug(result) == slug, (state, result.stdout)
        assert out.exists() == (state == "empty"), f"{state} target must stay as it was"
        assert list(out.iterdir()) == [] if out.exists() else True


@posix_only
def test_vendor_patches_under_a_config_v2_rule_set_equals_the_package_env_oracle(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    _publish_rules(ocx, unique_repo, tmp_path, _glob_rule("site", base, companion))
    oracle = _oracle_project(ocx, project)
    assert COMPANION_KEY in {i["key"] for i in oracle}, "control: the rule is live"
    out = tmp_path / "out"

    _vendor_json(ocx, project, out, PATCHES_ON)

    child = _launch(ocx, out, project)
    assert child[COMPANION_KEY] == "present"
    _assert_env_equals_oracle(ocx, out, oracle, child)
    assert _row(_manifest(out), base)["patches"]


def test_vendor_patches_builds_the_patch_set_for_the_request_platform(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    """The companion and the base have a build for a platform that is not the host's only."""
    foreign = _foreign_platform()
    companion = _companion(
        ocx, f"{unique_repo}_cmp", tmp_path / "cmp", platform=foreign
    )
    base = make_package(
        ocx,
        f"{unique_repo}_base",
        "1.0.0",
        tmp_path / "base",
        bins=["tool.exe" if foreign.startswith("windows") else "tool"],
        binaries=["tool"],
        platform=foreign,
    )
    project = _project(ocx, tmp_path / "proj", {"tool": base})
    _patch_v1(ocx, registry, tmp_path, [base], [companion])
    out = tmp_path / "out"

    result = _vendor_raw(ocx, project, out, PATCHES_ON, platform=foreign)

    assert result.returncode == 0, (result.stdout, result.stderr)
    manifest = _manifest(out)
    assert manifest["platform"]["os"] == foreign.split("/")[0]
    assert _row(manifest, base)["patches"]
    assert _has_row(manifest, companion)


@posix_only
@pytest.mark.parametrize("mode", ["strict", "required", "optional"])
def test_vendor_patches_companion_without_a_build_for_the_platform_fails_in_every_mode(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, mode: str
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(
        ocx, f"{unique_repo}_cmp", tmp_path / "cmp", platform=_foreign_platform()
    )
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    _publish_rules(
        ocx, unique_repo, tmp_path, _glob_rule("site", base, companion, mode)
    )

    # `ocx exec` fails the same companion with the same cause under `strict` and `required`, and skips it under `optional`.
    _assert_refused(ocx, tmp_path, project, EXIT_NOT_FOUND, "package_not_found")


@posix_only
@pytest.mark.parametrize("mode", ["strict", "required", "optional"])
def test_vendor_patches_rule_that_cannot_be_evaluated_fails_in_every_mode(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, mode: str
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    _publish_rules(
        ocx,
        unique_repo,
        tmp_path,
        _script_rule("scripted", companion, mode),
        scripts={SCRIPT: FAILING_SCRIPT},
    )

    # `ocx exec` fails the same rule with this cause under `strict` and skips it under `required` and `optional`.
    _assert_refused(
        ocx,
        tmp_path,
        ocx.ocx_home,
        65,
        "patch_rule_script_failed",
        identifiers=(base.fq,),
    )


@posix_only
def test_vendor_patches_offline_fails_on_a_root_whose_descriptor_was_never_looked_up(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    _ocx(ocx, world.project, "pull")
    online = tmp_path / "online"
    _vendor_json(ocx, world.project, online, PATCHES_ON, root=("--offline",))
    assert COMPANION_KEY in _launch(ocx, online, world.project), "control: recorded"
    # What the pull recorded of the descriptor lookups goes; the packages stay.
    shutil.rmtree(ocx.ocx_home / "state" / "patch-descriptors")

    _assert_refused(
        ocx,
        tmp_path,
        world.project,
        EXIT_OFFLINE,
        "offline_mode",
        root=("--offline",),
    )


@posix_only
def test_vendor_patches_offline_fails_on_a_companion_that_is_not_in_the_store(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    _ocx(ocx, project, "pull")
    store = ocx.ocx_home / "packages"
    held = set(store.glob("*/*/*/*"))
    _publish_rules(ocx, unique_repo, tmp_path, _glob_rule("site", base, companion))
    layers = ocx.ocx_home / "layers"
    held_layers = set(layers.glob("*/*/*/*"))
    ocx.run("patch", "sync")  # admits the rule set and fetches the companion
    # `ocx clean` keeps it: the patch state roots the companion. Its package and layers go by hand, so
    # nothing the offline run could assemble it from is left; the rule set has no layer of its own.
    fetched = (set(store.glob("*/*/*/*")) - held) | (
        set(layers.glob("*/*/*/*")) - held_layers
    )
    assert fetched, "setup: the sync must have stored the companion"
    for path in fetched:
        remove_package_tree(path)
    offline_env = _run(ocx, [str(ocx.binary), "--offline", "env", "--pinned"], project)
    assert offline_env.returncode != 0, "control: `ocx env` cannot compose it offline"

    # `ocx env` reports `package_not_found` (79) here; a vendored tree fails with the mode, `offline_mode` (81).
    _assert_refused(
        ocx, tmp_path, project, EXIT_OFFLINE, "offline_mode", root=("--offline",)
    )


@posix_only
def test_vendor_patches_applies_the_patches_of_a_home_synced_by_config_update(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path
) -> None:
    base = _named_probe(ocx, f"{unique_repo}_base", tmp_path / "base")
    companion = _companion(ocx, f"{unique_repo}_cmp", tmp_path / "cmp")
    project = _project(ocx, tmp_path / "proj", {"probe": base})
    rules = _push_rules(ocx, unique_repo, tmp_path, _glob_rule("site", base, companion))
    seed = f"{ocx.registry}/{unique_repo}_seed:1.0.0"
    documents.push_config_v2(
        ocx, seed, f'[patches]\nsources = ["{rules}"]\n', tmp_path / "seed"
    )
    assert not (ocx.ocx_home / "config.toml").exists(), "setup: an empty home"
    sync_env = {"OCX_MANAGED_CONFIG": seed, "OCX_NO_CONFIG_REFRESH": "1"}
    update = _run(ocx, [str(ocx.binary), "config", "update"], project, sync_env)
    assert update.returncode == 0, update.stderr
    out = tmp_path / "out"

    _vendor_json(ocx, project, out, PATCHES_ON, env=sync_env)

    assert _launch(ocx, out, project)[COMPANION_KEY] == "present"
    assert _row(_manifest(out), base)["patches"]


# ---------------------------------------------------------------------------
# The switch and `--manifest-only`
# ---------------------------------------------------------------------------


@posix_only
@pytest.mark.parametrize("how", ["flag", "variable"])
def test_vendor_patches_manifest_only_writes_the_bytes_it_writes_with_the_switch_off(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, registry: str, how: str
) -> None:
    world = _world(ocx, unique_repo, tmp_path, registry)
    off, on = tmp_path / "off", tmp_path / "on"
    store = ocx.ocx_home / "packages"

    _vendor_json(ocx, world.project, off, "--manifest-only")
    held = set(store.glob("*/*/*/*"))
    if how == "flag":
        _vendor_json(ocx, world.project, on, "--manifest-only", PATCHES_ON)
    else:
        _vendor_json(
            ocx, world.project, on, "--manifest-only", env={"OCX_VENDOR_PATCHES": "1"}
        )

    assert (on / "manifest.json").read_bytes() == (off / "manifest.json").read_bytes()
    assert _tree(on) == _tree(off)
    assert set(store.glob("*/*/*/*")) == held, "no companion is fetched"
    assert b'"patches"' not in (on / "manifest.json").read_bytes()


@pytest.mark.parametrize(
    "argv",
    [("about",), ("vendor", "-o", "out"), ("package", "vendor", "-o", "out", "x:1")],
    ids=["about", "vendor", "package-vendor"],
)
def test_vendor_patches_variable_that_is_not_a_boolean_exits_78_naming_it(
    ocx: OcxRunner, tmp_path: Path, argv: tuple[str, ...]
) -> None:
    result = _run(
        ocx,
        [str(ocx.binary), "--format", "json", *argv],
        tmp_path,
        {"OCX_VENDOR_PATCHES": "maybe"},
    )

    assert result.returncode == EXIT_CONFIG, (result.stdout, result.stderr)
    message = result.stdout + result.stderr
    assert "OCX_VENDOR_PATCHES" in message
    assert "maybe" not in message, "the message names the variable, not its value"
