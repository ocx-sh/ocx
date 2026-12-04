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
from pathlib import Path
from typing import Any
from uuid import uuid4

import pytest
from jsonschema import Draft202012Validator

from src.helpers import make_package
from src.runner import OcxRunner, PackageInfo, current_platform, registry_dir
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
    algorithm, _, hex_part = package["pinned_digest"].partition(":")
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
    ocx.plain("patch", "publish", "--descriptor", str(descriptor), base.fq)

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
    assert manifest["vendor"]["link_mode"] == {"symlink": mode, "hardlink": mode}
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
