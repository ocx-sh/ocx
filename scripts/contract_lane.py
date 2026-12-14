#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Run the vendored naming and shape lints over the contract documents, as a shrink-only ratchet.

    scripts/contract_lane.py lint [--golden DIR] [--lane DIR] [--contract PATH] [--emit-known]
                                  [--emit-pinned [RULE ...]]
    scripts/contract_lane.py samples --bin PATH [--golden DIR] [--lane DIR] [--emit-known]

Each vendored script's self-test runs first. Then the surface lint reads `surface.json` from the
golden directory and the schema lint reads the class table, both with the lane vocabulary and
exemptions. A finding is keyed by rule, tool, file name and pointer (or command and flag); the
message is not part of the key, because it carries counts that move.

Exit 0: the findings equal `known-findings.json` (a missing file is an empty set).
Exit 1: a finding is not listed, or a listed finding is no longer produced; both lists are printed,
so the file only shrinks. Exit 2: a script exits 2, crashes or prints no JSON, or the known file is
malformed. `--emit-known` prints the known-findings content for the current findings and exits 0.

A `[[pin]]` of scope `all` silences a rule everywhere (the vendored schema lint has no narrower scope), so a
new violation of that rule would go unseen. For the rules named in `pinned-findings.json` (an object: rule
id to sorted list of keys, the key form above) the wrapper therefore runs both lints a second time on a
temporary copy of the exemptions file without the pins of those rules, keeps the findings of those rules and
compares them with the list: a finding that is not listed fails (the rule id is printed), a listed finding
that is gone fails as stale. A rule that is not in the file is not compared. `--emit-pinned [RULE ...]`
prints the object for the named rules (those of the file when none are named) and exits 0. A missing file
means no second run.

`samples` runs the vendored sample lint's self-test once, then the lint over `cases.toml` and the surface
file in the lane directory (lane vocabulary and exemptions), against the binary `--bin` (a path, resolved against the working directory), and keys
the findings as above, and fails (exit 1) a `success` case whose command exits non-zero. Its own ratchet is `known-case-findings.json`: exit 1 for a finding that is not
listed and for a listed finding no longer produced, 0 when the sets are equal, 2 when the script crashes,
prints no findings document, or the known file is missing or malformed. `--emit-known` prints the current set. A run prints `cases run: N`, the number of rows it executed.

Never runs the differs: a break is the Rust gate's call. Proofs: scripts/tests/test_contract_lane.py.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CHECKS = '.claude/skills/cli-json-reference/checks'
SELF_TEST = '--self-test'
KNOWN = 'known-findings.json'
PINNED = 'pinned-findings.json'
KNOWN_CASES = 'known-case-findings.json'
UNPINNED_PREFIX = 'exemptions-unpinned-'


def run(argv: list[str]) -> tuple[int, str]:
    """Run one vendored script from the repository root; -B -I keeps it hermetic."""
    done = subprocess.run(
        argv, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", check=False
    )
    return done.returncode, done.stdout + (done.stderr if done.returncode == 2 else "")


def _script(name: str, *args: str) -> list[str]:
    return [sys.executable, "-B", "-I", f"{CHECKS}/{name}", *args]


def run_case(argv: list[str], cwd: Path) -> int:
    """Exit code of one case command, run as the sample lint runs it (own HOME, a bare environment, no stdin) but with a 120 s timeout."""
    with tempfile.TemporaryDirectory() as home:
        env = {k: os.environ[k] for k in ("PATH", "SYSTEMROOT") if k in os.environ}
        env.update(HOME=home, USERPROFILE=home, NO_COLOR="1", TERM="dumb", PAGER="cat", COLUMNS="200")
        try:
            done = subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=120, check=False)
        except subprocess.TimeoutExpired as err:
            raise SystemExit(f"contract_lane: {' '.join(argv)} timed out") from err
    return done.returncode


def key(finding: dict) -> list[str]:
    where = finding.get("pointer")
    if where is None:
        where = f"{finding.get('command', '')} {finding.get('flag', '')}".strip()
    if not where:
        # A root-level finding of a tool keys as "/"; a gate finding (a stale row, FAM-GATE-05) has no tool,
        # so its message names the row.
        where = "/" if finding.get("tool") else finding.get("message", "")
    return [finding["rule"], finding.get("tool", ""), Path(finding["path"]).name, where]


def collect(golden: Path, lane: Path, contract: Path, exemptions: Path | None = None, self_test: bool = True) -> list[list[str]]:
    """Every finding key; raises SystemExit(2) when a script breaks."""
    if self_test:
        for name in ("surface_lint.py", "schema_lint.py"):
            code, out = run(_script(name, SELF_TEST))
            if code != 0:
                raise SystemExit(f"contract_lane: {name} {SELF_TEST} exited {code}\n{out}")
    exemptions = exemptions or lane / "exemptions.toml"
    lane_args = ["--vocabulary", str(lane / "vocabulary.toml"), "--exemptions", str(exemptions), "--format", "json"]
    runs = [
        _script("surface_lint.py", str(golden / "surface.json"), *lane_args),
        _script("schema_lint.py", "--contract", str(contract), *lane_args),
    ]
    keys: list[list[str]] = []
    for argv in runs:
        code, out = run(argv)
        if code not in (0, 1):
            raise SystemExit(f"contract_lane: {argv[3].rsplit('/', 1)[-1]} exited {code}\n{out}")
        try:
            keys += [key(f) for f in json.loads(out)["findings"]]
        except (ValueError, KeyError, TypeError) as err:
            raise SystemExit(f"contract_lane: {argv[3].rsplit('/', 1)[-1]} printed no findings document: {err}") from err
    return sorted(keys)


def collect_samples(binary: Path, golden: Path, lane: Path) -> tuple[list[list[str]], list[str], int]:
    """The finding keys of the sample lint over the cases table, one line per `success` case whose command
    exits non-zero (the vendored lint has no such rule), and the number of cases run. Both read a copy of the cases tree, because `lock`
    and `update` rewrite the fixture project. Raises SystemExit(2) when a script breaks."""
    binary = binary.resolve()
    code, out = run(_script("json_sample_lint.py", SELF_TEST))
    if code != 0:
        raise SystemExit(f"contract_lane: json_sample_lint.py {SELF_TEST} exited {code}\n{out}")
    with tempfile.TemporaryDirectory(prefix="contract-lane-cases-") as scratch:
        base = Path(scratch)
        shutil.copy(lane / "cases.toml", base / "cases.toml")
        if (lane / "cases").is_dir():
            shutil.copytree(lane / "cases", base / "cases")
        argv = _script(
            "json_sample_lint.py",
            "--cases", str(base / "cases.toml"),
            "--surface", str(golden / "surface.json"),
            "--vocabulary", str(lane / "vocabulary.toml"),
            "--exemptions", str(lane / "exemptions.toml"),
            "--format", "json",
            "--", str(binary),
        )
        code, out = run(argv)
        if code not in (0, 1):
            raise SystemExit(f"contract_lane: json_sample_lint.py exited {code}\n{out}")
        try:
            keys = sorted(key(f) for f in json.loads(out)["findings"])
        except (ValueError, KeyError, TypeError) as err:
            raise SystemExit(f"contract_lane: json_sample_lint.py printed no findings document: {err}") from err
        failures = []
        cases = tomllib.loads((base / "cases.toml").read_text(encoding="utf-8"))["case"]
        ran = 0
        for case in cases:
            with tempfile.TemporaryDirectory(prefix="contract-lane-empty-") as empty:
                status = run_case([str(binary), *case["argv"]], base / case["cwd"] if "cwd" in case else Path(empty))
            ran += 1
            if case["type"] == "success" and status != 0:
                failures.append(f"success case exits {status}: {case['command']} ({' '.join(case['argv'])})")
    return keys, failures, ran


def report(found: list[list[str]], known: list[list[str]], name: str) -> bool:
    """Print the new and the gone findings against `name`; True when either exists."""
    new = [k for k in found if k not in known]
    gone = [k for k in known if k not in found]
    for label, rows in ((f"new finding, not in {name}", new), (f"listed finding no longer produced, remove it from {name}", gone)):
        for row in rows:
            print(f"{label}: {' '.join(row)}")
    return bool(new or gone)


def without_pins(exemptions: Path, rules: set[str]) -> str:
    """The exemptions text minus every `[[pin]]` of `rules`; each `decision` made absolute, because the copy lives elsewhere."""
    head, *blocks = re.split(r"(?m)^(?=\[\[)", exemptions.read_text(encoding="utf-8"))
    kept = [head]
    for block in blocks:
        row = tomllib.loads(block)
        if block.startswith("[[pin]]") and row["pin"][0]["rule"] in rules:
            continue
        target, _, anchor = row[block[2:block.index("]]")]][0]["decision"].partition("#")
        absolute = (exemptions.parent / target).resolve()
        line = f'decision = "{absolute}#{anchor}"'
        kept.append(re.sub(r'(?m)^decision = ".*"$', lambda _, line=line: line, block))
    return "".join(kept)


def collect_pinned(golden: Path, lane: Path, contract: Path, rules: set[str]) -> dict[str, list[list[str]]]:
    """The findings of `rules` with their pins removed. The lints print FAM-GATE-05 and FAM-GATE-06 for
    the missing pins; those carry another rule id, so the filter by rule drops them."""
    text = without_pins(lane / "exemptions.toml", rules)
    handle, name = tempfile.mkstemp(prefix=UNPINNED_PREFIX, suffix=".toml")
    try:
        with open(handle, "w", encoding="utf-8") as out:
            out.write(text)
        found = collect(golden, lane, contract, Path(name), self_test=False)
    finally:
        Path(name).unlink(missing_ok=True)
    return {rule: [k for k in found if k[0] == rule] for rule in sorted(rules)}


def load_known(path: Path) -> list[list[str]]:
    if not path.exists():
        return []
    try:
        known = json.loads(path.read_text(encoding="utf-8"))
        if not all(isinstance(k, list) and len(k) == 4 and all(isinstance(s, str) for s in k) for k in known):
            raise ValueError("every entry must be [rule, tool, file, where]")
    except (ValueError, TypeError) as err:
        raise SystemExit(f"contract_lane: {path} is malformed: {err}") from err
    return sorted(known)


def load_pinned(path: Path) -> dict[str, list[list[str]]]:
    if not path.exists():
        return {}
    try:
        listed = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(listed, dict) or not all(isinstance(rule, str) for rule in listed):
            raise ValueError("must be an object: rule id to list of keys")
        for rule, keys in listed.items():
            if not all(isinstance(k, list) and len(k) == 4 and all(isinstance(s, str) for s in k) and k[0] == rule for k in keys):
                raise ValueError(f"every key of {rule} must be [{rule}, tool, file, where]")
    except (ValueError, TypeError) as err:
        raise SystemExit(f"contract_lane: {path} is malformed: {err}") from err
    return {rule: sorted(keys) for rule, keys in listed.items()}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Lint the contract documents against the lane rules; findings may only shrink."
    )
    sub = parser.add_subparsers(dest="command", required=True)
    lint = sub.add_parser("lint", help="run the surface and schema lints and compare with known-findings.json")
    lint.add_argument("--golden", type=Path, default=Path("crates/ocx_schema/tests/golden"), metavar="DIR", help="directory holding surface.json")
    lint.add_argument("--lane", type=Path, default=Path("crates/ocx_schema/contract/lane"), metavar="DIR", help="directory holding vocabulary.toml, exemptions.toml and known-findings.json")
    lint.add_argument("--contract", type=Path, default=Path("crates/ocx_schema/contract/contract.toml"), metavar="PATH", help="the document class table")
    lint.add_argument("--emit-known", action="store_true", help="print the known-findings content for the current findings and exit 0")
    lint.add_argument("--emit-pinned", nargs="*", metavar="RULE", help="print the pinned-findings content for the named rules (those of the file when none) and exit 0")
    samples = sub.add_parser("samples", help="run the sample lint over cases.toml and compare with known-case-findings.json")
    samples.add_argument("--bin", type=Path, required=True, metavar="PATH", help="path of the binary the cases run; resolved against the working directory")
    samples.add_argument("--golden", type=Path, default=Path("crates/ocx_schema/tests/golden"), metavar="DIR", help="directory holding surface.json")
    samples.add_argument("--lane", type=Path, default=Path("crates/ocx_schema/contract/lane"), metavar="DIR", help="directory holding cases.toml, vocabulary.toml, exemptions.toml and known-case-findings.json")
    samples.add_argument("--emit-known", action="store_true", help="print the known-case-findings content for the current findings and exit 0")
    args = parser.parse_args(argv)

    if args.command == "samples":
        try:
            found, failures, ran = collect_samples(args.bin, args.golden, args.lane)
            if args.emit_known:
                print("[\n" + ",\n".join(json.dumps(k) for k in found) + "\n]" if found else "[]")
                return 0
            if not (args.lane / KNOWN_CASES).exists():
                raise SystemExit(f"contract_lane: {args.lane / KNOWN_CASES} is missing")
            known = load_known(args.lane / KNOWN_CASES)
        except SystemExit as err:
            print(err.code, file=sys.stderr)
            return 2
        except (OSError, ValueError, KeyError) as err:  # an interpreter that cannot start, undecodable output; a traceback would exit 1
            print(f"contract_lane: {type(err).__name__}: {err}", file=sys.stderr)
            return 2
        print(f"cases run: {ran}")
        for line in failures:
            print(line)
        return 1 if report(found, known, KNOWN_CASES) or failures else 0

    try:
        found = collect(args.golden, args.lane, args.contract)
        if args.emit_known:
            print("[\n" + ",\n".join(json.dumps(k) for k in found) + "\n]" if found else "[]")
            return 0
        known = load_known(args.lane / KNOWN)
        listed = load_pinned(args.lane / PINNED)
        if args.emit_pinned is not None:
            current = collect_pinned(args.golden, args.lane, args.contract, set(args.emit_pinned or listed))
            print(json.dumps(current, indent=2))
            return 0
        pinned = collect_pinned(args.golden, args.lane, args.contract, set(listed)) if listed else {}
    except SystemExit as err:
        print(err.code, file=sys.stderr)
        return 2
    except (OSError, ValueError, KeyError) as err:  # the wrapper's own reads (exemptions, TOML); a traceback would exit 1
        print(f"contract_lane: {type(err).__name__}: {err}", file=sys.stderr)
        return 2

    failed = report(found, known, KNOWN)
    for rule, keys in pinned.items():
        for row in (k for k in keys if k not in listed[rule]):
            print(f"new finding of a pinned rule, not in {PINNED}: {' '.join(row)}")
            failed = True
        for row in (k for k in listed[rule] if k not in keys):
            print(f"listed finding of a pinned rule no longer produced, remove it from {PINNED}: {' '.join(row)}")
            failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
