#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Run every query recipe against the regenerated fixture and diff it against its golden output (TEL-QRY-11).

    python3 -I run_recipes.py [--duckdb PATH] [--update] QUERY_DIR
    python3 -I run_recipes.py --self-test

QUERY_DIR holds views-json.sql, the qNN-*.sql recipes, expected/ and fixture/gen.py. The runner
generates the fixture (seed 42, fixed clock) into a temporary directory, then drives the DuckDB
binary once per recipe: `duckdb -csv`, the views, the recipe. Output below the first line must equal
expected/<recipe>.txt below ITS first line, which reads `-- duckdb <version>`. --update rewrites the
goldens. Without a DuckDB binary the run prints `did not run: duckdb absent` and exits 0.

Exit codes: 0 clean (or did not run), 1 findings, 2 usage error.
"""

from __future__ import annotations

import argparse
import difflib
import filecmp
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

END_EPOCH = "1796342400"  # fixed clock (2026-12-04): the fixture never moves
HEADER = re.compile(r"^-- duckdb \d+\.\d+")


def split(text: str) -> tuple[str, str]:
    head, _, body = text.partition("\n")
    return head, body


def compare(expected: str, actual: str, name: str) -> list[str]:
    """Findings for one recipe: a missing version header, or a body that differs."""
    head, body = split(expected)
    if not HEADER.match(head):
        return [f"{name}: golden has no '-- duckdb <version>' first line"]
    want, got = body.splitlines(), split(actual)[1].splitlines()
    if want == got:
        return []
    diff = difflib.unified_diff(want, got, "expected", "actual", lineterm="", n=1)
    return [f"{name}: output differs from the golden", *list(diff)[:20]]


def empty_findings(out: str) -> list[str]:
    """Findings for a recipe run over input with no spans: a nan or inf value is a division by zero."""
    return [
        f"empty input: non-finite value in {line!r}"
        for line in out.splitlines()[1:]
        if re.search(r"(?i)\b-?(nan|inf)\b", line)
    ]


def run_duckdb(duckdb: str, views: Path, recipe: Path, data: Path) -> tuple[str, str]:
    cmd = [duckdb, "-csv", "-init", os.devnull, "-cmd", f"SET VARIABLE data_dir='{data}';"]
    cmd += ["-cmd", f".read {views}", "-c", f".read {recipe}"]
    try:
        done = subprocess.run(cmd, capture_output=True, text=True, check=False, timeout=300)  # noqa: S603
    except subprocess.TimeoutExpired:
        return "", "timed out after 300 s"
    return done.stdout, done.stderr if done.returncode else ""


def run(query_dir: Path, duckdb: str, update: bool) -> list[str]:
    version = subprocess.run([duckdb, "--version"], capture_output=True, text=True, check=False)  # noqa: S603
    found = re.match(r"v?(\d+\.\d+\.\d+)", version.stdout)
    if not found:
        return [f"cannot read the version of {duckdb}: {version.stdout!r}"]
    header = f"-- duckdb {found.group(1)}"
    views, gen = query_dir / "views-json.sql", query_dir / "fixture" / "gen.py"
    recipes = sorted(query_dir.glob("q[0-9][0-9]-*.sql"))
    if not (views.is_file() and gen.is_file() and recipes):
        return [f"{query_dir}: needs views-json.sql, fixture/gen.py and qNN-*.sql recipes"]
    findings: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        data = Path(tmp)
        cmd = [sys.executable, "-I", str(gen), "--out", str(data), "--end-epoch", END_EPOCH]
        subprocess.run(cmd, check=True, capture_output=True)  # noqa: S603
        committed = query_dir / "fixture" / "manifest.csv"
        if update:
            shutil.copyfile(data / "manifest.csv", committed)
        elif not committed.is_file() or not filecmp.cmp(
            committed, data / "manifest.csv", shallow=False
        ):
            findings.append("fixture/manifest.csv differs from the manifest gen.py writes")
        for recipe in recipes:
            out, err = run_duckdb(duckdb, views, recipe, data)
            golden = query_dir / "expected" / f"{recipe.stem}.txt"
            if err or len(out.strip().splitlines()) < 2:
                findings.append(
                    f"{recipe.name}: duckdb failed or printed no data row {err.strip()[:300]}"
                )
            elif update:
                golden.parent.mkdir(exist_ok=True)
                golden.write_text(f"{header}\n{out}")
            elif golden.is_file():
                findings += compare(golden.read_text(), f"{header}\n{out}", recipe.name)
            else:
                findings.append(f"{recipe.name}: no golden in expected/")
        empty = Path(tmp).parent / f"{Path(tmp).name}-empty"
        shutil.copytree(data, empty)
        (empty / "traces.jsonl").write_text('{"resourceSpans":[]}\n')
        q07 = query_dir / "q07-rerun-flake.sql"
        if q07.is_file():
            out, err = run_duckdb(duckdb, views, q07, empty)
            findings += [f"q07 on empty input: {err.strip()[:300]}"] if err else empty_findings(out)
        shutil.rmtree(empty, ignore_errors=True)
        stems = {r.stem for r in recipes}
        findings += [
            f"{g.name}: orphan golden, no recipe {g.stem}.sql"
            for g in sorted((query_dir / "expected").glob("*.txt"))
            if g.stem not in stems
        ]
    return findings


def self_test() -> int:
    """Pairs in fixtures/recipes: <case>.expected.txt and <case>.actual.txt; a case named bad-* must find something."""
    fixtures = Path(__file__).resolve().parent / "fixtures" / "recipes"
    cases = sorted(p.name.removesuffix(".expected.txt") for p in fixtures.glob("*.expected.txt"))
    failures = [] if cases else ["no fixtures/recipes pairs"]
    for case in cases:
        found = compare(
            (fixtures / f"{case}.expected.txt").read_text(),
            (fixtures / f"{case}.actual.txt").read_text(),
            case,
        )
        if bool(found) != case.startswith("bad-"):
            failures.append(
                f"{case}: expected {'findings' if case.startswith('bad-') else 'none'}, got {found}"
            )
    if (
        not empty_findings("a,b\nALL,0,0,0,0,-nan")
        or empty_findings("a,b\nALL,0,0,0,0,\n")
        or empty_findings("a,b\nx,1,2.5")
    ):
        failures.append("empty_findings: nan not caught or clean row flagged")
    print("\n".join(failures) or f"self-test ok ({len(cases)} cases)")
    return 1 if failures else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("query_dir", nargs="?", type=Path, help="the queries directory")
    ap.add_argument("--duckdb", default="duckdb", help="DuckDB binary (default: duckdb on PATH)")
    ap.add_argument("--update", action="store_true", help="rewrite the golden outputs")
    ap.add_argument("--self-test", action="store_true", help="test the diff and header logic only")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if not args.query_dir or not args.query_dir.is_dir():
        ap.error("QUERY_DIR is required and must be a directory")
    if not args.duckdb:
        ap.error("--duckdb is empty: an unset shell variable? Pass a binary name or path")
    duckdb = shutil.which(args.duckdb)
    if not duckdb:
        print("did not run: duckdb absent")
        return 0
    findings = run(args.query_dir, duckdb, args.update)
    print("\n".join(findings) or ("goldens updated" if args.update else "recipes ok"))
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
