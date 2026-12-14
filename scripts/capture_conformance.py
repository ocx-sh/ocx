#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Recapture the `captured_*` cases of the conformance corpus.

    python3 scripts/capture_conformance.py --ocx target/debug/ocx [CASE ...]

Run by hand, once per recapture, against a `cargo build -p ocx --features
ocx/__testing` binary (the placeholder build provenance the corpus keeps). Never
run it from CI or from a gate: the corpus is static, a run decodes the committed
bytes, and a recapture is a reviewed diff.

Each case runs the binary offline in an empty `OCX_HOME` and writes
`instance.json` only. `expect.json` is hand-reviewed and never written, but its
`exit_code` must equal the run's exit status. Every selected case is captured
first and the files are replaced only when all succeeded, so a failed run leaves
the corpus as it was. A case marked `keep_by_hand` cannot be reproduced by a
run: a default run skips it with one printed line, and naming it recaptures it. The
run's temporary home becomes `/home/conformance`, its temporary project becomes
`/work/project`, and clock values and the project key are set to fixed values
by pointer, so two runs in two temporary directories give identical bytes.

Exit codes: 0 done, 1 a case failed (stdout is not JSON, or the exit status differs from `expect.json`), 2 usage.

Stdlib only; `scripts/tests/test_capture_conformance.py` shows it red and green.
"""

from __future__ import annotations

import argparse
import contextlib
import dataclasses
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
CONTRACT = REPO_ROOT / "crates" / "ocx_schema" / "contract"
CORPUS = CONTRACT / "conformance"
GOLDEN = REPO_ROOT / "crates" / "ocx_schema" / "tests" / "golden"

CONFORMANCE_HOME = "/home/conformance"
CONFORMANCE_PROJECT = "/work/project"
FIXED_CLOCK = "2026-01-01T00:00:00Z"
FIXED_PROJECT_KEY = "f7402b70dc87a620"

# Pointers whose value is the run's clock; `*` matches every list index or object key.
CLOCKS = ("/watch_set/*/modified_at", "/stamp_written_at", "/lock/generated_at")


class UsageError(Exception):
    """The argv breaks a rule of the script; `main` exits 2."""


class CaptureError(Exception):
    """A case did not capture; `main` exits 1."""


@dataclasses.dataclass(frozen=True)
class Case:
    argv: list[str]
    # `home`: run in the empty home. `project`: a locked, allowed project. `project_stale`: its
    # declaration changed after the lock. `bundle`: a built bundle and its receipt.
    cwd: str = "home"
    redact: tuple[str, ...] = CLOCKS
    # Why a run cannot reproduce the committed instance; the file is edited by hand.
    keep_by_hand: str = ""


_PROJECT_TOML = "[tools]\n"
_STALE_TOML = "[tools]\n[group.extra.tools]\n"
_BUNDLE = ["package", "create", "pkg", "-o", "x.tar.xz", "--platform", "linux/amd64"]

_SHELL_STATE_NOTE = "binary path and consent.json size depend on the run's binary and temporary path length"

# argv of each case, reconstructed from the committed instance: a recapture that differs beyond
# the redactions is a finding for the reviewer, not a fixture to bend.
TABLE: dict[str, Case] = {
    "captured_about": Case(["--offline", "about"]),
    "captured_clean_empty": Case(["--offline", "clean"], "project"),
    "captured_config_update_not_configured": Case(["--offline", "config", "update"]),
    "captured_env_empty": Case(["--offline", "env"], "project"),
    "captured_error_context_identifier": Case(
        ["--offline", "package", "sbom", "ocx.sh/x"],
        keep_by_hand="no hermetic command emits error.context.identifier; the committed context is kept",
    ),
    "captured_error_invalid_command_line": Case(["--offline", "launcher", "exec"]),
    "captured_error_lock_stale": Case(["--offline", "pull"], "project_stale"),
    "captured_error_no_project": Case(["--offline", "env"]),
    "captured_error_not_found": Case(["--offline", "package", "receipt", "x.tar.xz"]),
    "captured_error_offline_index_blocked": Case(
        ["--offline", "package", "env", "ocx.sh/nope/x:1"]
    ),
    "captured_error_unknown_subcommand": Case(["--offline", "paths"]),
    "captured_index_catalog_empty": Case(["--offline", "index", "catalog"]),
    "captured_index_list_unknown_package": Case(
        ["--offline", "index", "list", "ocx.sh/nope/x"]
    ),
    "captured_lock_empty": Case(["--offline", "lock"], "project"),
    "captured_logout": Case(["--offline", "logout", "ocx.sh"]),
    "captured_package_receipt": Case(
        ["--offline", "package", "receipt", "x.tar.xz"], "bundle"
    ),
    "captured_pull_dry_run_empty": Case(["--offline", "pull", "--dry-run"], "project"),
    "captured_pull_empty": Case(["--offline", "pull"], "project"),
    "captured_shell_state": Case(
        ["--offline", "shell", "state"],
        "project",
        keep_by_hand=_SHELL_STATE_NOTE,
    ),
    "captured_shell_state_verbose": Case(
        ["--offline", "shell", "state", "--verbose"],
        "project",
        keep_by_hand=_SHELL_STATE_NOTE,
    ),
    "captured_status": Case(["--offline", "status"], "project"),
    "captured_update_check_drift": Case(
        ["--offline", "update", "--check"], "project_stale"
    ),
    "captured_update_unchanged": Case(["--offline", "update"], "project"),
    "captured_version": Case(["--offline", "version"]),
    "captured_version_verbose": Case(["--offline", "version", "--verbose"]),
}


def build_argv(argv: list[str]) -> list[str]:
    """The binary's argv: refuses a run that could reach the network, adds `--format json`."""
    if "--offline" not in argv:
        raise UsageError("argv lacks --offline: a capture never reaches the network")
    if "--format" in argv:
        return list(argv)
    return ["--offline", "--format", "json", *[a for a in argv if a != "--offline"]]


def _set_pointer(node: object, parts: list[str], value: str) -> None:
    if not parts:
        return
    head, rest = parts[0], parts[1:]
    if isinstance(node, dict):
        keys = list(node) if head == "*" else [head] if head in node else []
        children = [(k, node[k]) for k in keys]
    elif isinstance(node, list):
        idx = (
            range(len(node))
            if head == "*"
            else [int(head)]
            if head.isdigit() and int(head) < len(node)
            else []
        )
        children = [(i, node[i]) for i in idx]
    else:
        return
    for key, child in children:
        if rest:
            _set_pointer(child, rest, value)
        else:
            node[key] = value  # type: ignore[index]


def _replace_strings(node: object, pairs: list[tuple[str, str]]) -> object:
    if isinstance(node, str):
        for old, new in pairs:
            node = node.replace(old, new)
        return node
    if isinstance(node, list):
        return [_replace_strings(v, pairs) for v in node]
    if isinstance(node, dict):
        return {k: _replace_strings(v, pairs) for k, v in node.items()}
    return node


def redact(
    document: dict, tmp_home: str, tmp_project: str, pointers: tuple[str, ...]
) -> dict:
    """Machine paths, the project key and the clock values of a run, set to the corpus's fixed values."""
    pairs = [(tmp_project, CONFORMANCE_PROJECT), (tmp_home, CONFORMANCE_HOME)]
    key = document.get("project_key")
    if isinstance(key, str) and key:
        pairs.append((key, FIXED_PROJECT_KEY))
    document = _replace_strings(document, pairs)  # type: ignore[assignment]
    for pointer in pointers:
        _set_pointer(document, pointer.lstrip("/").split("/"), FIXED_CLOCK)
    return document


def _ocx(
    ocx: Path, argv: list[str], cwd: Path, env: dict[str, str]
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(ocx), *build_argv(argv)],
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


def _prepare(ocx: Path, case: Case, project: Path, env: dict[str, str]) -> None:
    if case.cwd == "bundle":
        (project / "pkg" / "bin").mkdir(parents=True)
        (project / "pkg" / "bin" / "hello").write_text("hello\n")
        _ocx(ocx, ["--offline", *_BUNDLE], project, env)
    elif case.cwd in ("project", "project_stale"):
        (project / "ocx.toml").write_text(_PROJECT_TOML)
        _ocx(ocx, ["--offline", "lock"], project, env)
        _ocx(ocx, ["--offline", "shell", "allow"], project, env)
        if case.cwd == "project_stale":
            (project / "ocx.toml").write_text(_STALE_TOML)


def capture_one(ocx: Path, case: Case) -> tuple[bytes, int]:
    """Run one case in fresh temporary directories; return its redacted `instance.json` bytes and exit status."""
    with tempfile.TemporaryDirectory(prefix="ocx-capture-") as scratch:
        home, project = Path(scratch, "home"), Path(scratch, "project")
        home.mkdir()
        project.mkdir()
        env = {
            "PATH": os.environ.get("PATH", ""),
            "HOME": str(home),
            "OCX_HOME": str(home / ".ocx"),
            "NO_COLOR": "1",
        }
        _prepare(ocx, case, project, env)
        cwd = home if case.cwd == "home" else project
        done = _ocx(ocx, case.argv, cwd, env)
        try:
            document = json.loads(done.stdout)
        except json.JSONDecodeError as err:
            raise CaptureError(
                f"{' '.join(case.argv)}: stdout is not one JSON document ({err}); stderr: {done.stderr[:200]}"
            ) from err
        out = redact(document, str(home), str(project), case.redact)
        text = json.dumps(out, indent=2, ensure_ascii=False) + "\n"
        return text.encode(), done.returncode


def capture(table: dict[str, Case], ocx: Path, out: Path) -> None:
    """Capture every case, then publish in two phases.

    Phase 1 writes each instance to a temporary file beside its target. A
    failure removes those files and each case directory this run created, so
    no target changes; an output directory the run created stays, empty.
    Phase 2 renames each file onto its target. A failure removes the files not
    yet moved; targets already replaced stay, a mixed corpus that
    `git checkout` restores.
    """
    staged: dict[str, bytes] = {}
    for name, case in table.items():
        data, status = capture_one(ocx, case)
        expect = out / name / "expect.json"
        if not expect.is_file():
            expect = CORPUS / name / "expect.json"
        if expect.is_file():
            wanted = json.loads(expect.read_text())["exit_code"]
            if status != wanted:
                raise CaptureError(
                    f"{name}: exited {status}, expect.json says exit_code {wanted}"
                )
        else:
            print(f"no expect.json for {name}: exit status not checked")
        staged[name] = data
    temps: dict[Path, Path] = {}
    created: list[Path] = []
    for name, data in staged.items():
        target = out / name / "instance.json"
        temp = target.with_name(".instance.json.tmp")
        try:
            if not target.parent.exists():
                created.append(target.parent)
            target.parent.mkdir(parents=True, exist_ok=True)
            temps[temp] = target
            temp.write_bytes(data)
        except OSError as err:
            _discard(list(temps), created)
            raise CaptureError(f"{target}: {err}") from err
    pending = list(temps.items())
    for index, (temp, target) in enumerate(pending):
        try:
            os.replace(temp, target)
        except OSError as err:
            _discard([t for t, _ in pending[index:]], [])
            raise CaptureError(f"{target}: {err}") from err


def _discard(temps: list[Path], directories: list[Path]) -> None:
    """Best effort: a failure here must not hide the error that started the cleanup."""
    for temp in temps:
        with contextlib.suppress(OSError):
            temp.unlink(missing_ok=True)
    for directory in directories:
        with contextlib.suppress(OSError):
            directory.rmdir()


def _resolve(node: dict, defs_root: dict) -> list[dict]:
    """The schemas a node stands for: `$ref` followed, `allOf`, `anyOf` and `oneOf` flattened."""
    if "$ref" in node:
        target: object = defs_root
        for part in node["$ref"].lstrip("#/").split("/"):
            target = target[part]  # type: ignore[index]
        return _resolve(target, defs_root)  # type: ignore[arg-type]
    out = [node]
    for key in ("allOf", "anyOf", "oneOf"):
        for branch in node.get(key, []):
            out.extend(_resolve(branch, defs_root))
    return out


def _walk(schema: dict, pointer: str, defs_root: dict) -> bool:
    nodes = _resolve(schema, defs_root)
    for part in pointer.lstrip("/").split("/"):
        nxt: list[dict] = []
        for node in nodes:
            if part in node.get("properties", {}):
                nxt.extend(_resolve(node["properties"][part], defs_root))
            elif part.isdigit() and isinstance(node.get("items"), dict):
                nxt.extend(_resolve(node["items"], defs_root))
            elif isinstance(node.get("additionalProperties"), dict):
                nxt.extend(_resolve(node["additionalProperties"], defs_root))
        if not nxt:
            return False
        nodes = nxt
    return True


def check_pointers(corpus: Path, golden: Path) -> tuple[int, list[tuple[str, str]]]:
    """Every `fields` and `absent` pointer of the corpus, walked through its root schema.

    Returns how many pointers were read and the `(case, pointer)` pairs that name no property.
    """
    reports = json.loads((golden / "reports.json").read_text())
    errors = json.loads((golden / "errors.json").read_text())
    read, bad = 0, []
    for expect in sorted(corpus.glob("*/expect.json")):
        data = json.loads(expect.read_text())
        pointers = [*data.get("fields", {}), *data.get("absent", [])]
        if data["root"] == "ErrorDocument":
            schema, defs_root = errors, errors
        else:
            schema, defs_root = reports["reports"][data["root"]], reports
        for pointer in pointers:
            read += 1
            if not _walk(schema, pointer, defs_root):
                bad.append((expect.parent.name, pointer))
    return read, bad


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--ocx", required=True, type=Path, help="a `--features ocx/__testing` binary"
    )
    parser.add_argument(
        "--out", type=Path, default=CORPUS, help="corpus directory to write into"
    )
    parser.add_argument(
        "case", nargs="*", help="case names; default every captured case"
    )
    args = parser.parse_args(argv)
    unknown = [c for c in args.case if c not in TABLE]
    if unknown:
        print(f"unknown case: {', '.join(unknown)}", file=sys.stderr)
        return 2
    if not args.ocx.is_file():
        print(f"--ocx {args.ocx}: not a file", file=sys.stderr)
        return 2
    if args.case:
        table = {name: TABLE[name] for name in args.case}
    else:
        table = {n: c for n, c in TABLE.items() if not c.keep_by_hand}
        for name, case in TABLE.items():
            if case.keep_by_hand:
                print(f"skipped {name}: {case.keep_by_hand}")
    try:
        capture(table, args.ocx.resolve(), args.out)
    except UsageError as err:
        print(err, file=sys.stderr)
        return 2
    except CaptureError as err:
        print(err, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
