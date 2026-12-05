#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Delivery count check for a bulk exporter (TEL-RUN-09, TEL-QRY-05).

Counts distinct spans (traceId, spanId) or distinct log records in OTLP JSON
lines files written by a Collector file exporter (.jsonl and .jsonl.gz, one
file or a directory walked recursively), reports duplicates, and compares the
distinct count with --expected.

    python3 -I count_check.py [--signal spans|logs] [--expected N] [--at-least] PATH...
    python3 -I count_check.py --self-test

A log record has no span id. Its key is the attribute log.record.uid, event.id
or record.id when present, else the whole record (time, severity, body,
attributes, trace and span id). Two records that differ in nothing count as one.

Exit codes: 0 clean, 1 findings, 2 usage error or no input files.
"""

from __future__ import annotations

import argparse
import gzip
import json
import sys
from pathlib import Path

UID_KEYS = ("log.record.uid", "event.id", "record.id")


def input_files(paths: list[str]) -> list[Path]:
    files: list[Path] = []
    for raw in paths:
        path = Path(raw)
        if path.is_dir():
            files += sorted(
                p
                for p in path.rglob("*")
                if p.is_file() and p.name.endswith((".jsonl", ".jsonl.gz"))
            )
        elif path.is_file():
            files.append(path)
    return files


def lines_of(path: Path):
    opener = gzip.open if path.name.endswith(".gz") else open
    with opener(path, "rt", encoding="utf-8") as handle:
        yield from handle


def span_keys(doc: dict):
    for resource in doc.get("resourceSpans", []):
        for scope in resource.get("scopeSpans", []):
            for span in scope.get("spans", []):
                yield (span.get("traceId", ""), span.get("spanId", ""))


def log_keys(doc: dict):
    for resource in doc.get("resourceLogs", []):
        for scope in resource.get("scopeLogs", []):
            for record in scope.get("logRecords", []):
                attrs = {
                    a.get("key"): json.dumps(a.get("value"), sort_keys=True)
                    for a in record.get("attributes", [])
                }
                uid = next((attrs[k] for k in UID_KEYS if k in attrs), None)
                yield ("uid", uid) if uid else ("record", json.dumps(record, sort_keys=True))


def count(paths: list[str], signal: str) -> tuple[int, int, int, int]:
    """Return (files, total, distinct, unparsable lines)."""
    keys = span_keys if signal == "spans" else log_keys
    seen: set = set()
    total = bad = 0
    files = input_files(paths)
    for path in files:
        for line in lines_of(path):
            if not line.strip():
                continue
            try:
                doc = json.loads(line)
            except json.JSONDecodeError:
                bad += 1
                continue
            for key in keys(doc):
                total += 1
                seen.add(key)
    return len(files), total, len(seen), bad


def check(
    paths: list[str], signal: str, expected: int | None, at_least: bool
) -> tuple[list[str], int]:
    nfiles, total, distinct, bad = count(paths, signal)
    if nfiles == 0:
        return ["error: no .jsonl or .jsonl.gz files found"], 2
    out = [
        f"{signal}: files={nfiles} total={total} distinct={distinct} duplicates={total - distinct} unparsable_lines={bad}"
    ]
    findings = []
    if total - distinct:
        findings.append(
            f"TEL-RUN-09 {total - distinct} duplicate {signal} (same dedup key landed more than once)"
        )
    if bad:
        findings.append(f"TEL-RUN-09 {bad} line(s) are not JSON (a truncated or half-written file)")
    if expected is not None:
        if distinct < expected:
            findings.append(
                f"TEL-RUN-09 landed {distinct} of expected {expected} {signal}: {expected - distinct} lost"
            )
        elif distinct > expected and not at_least:
            findings.append(f"TEL-RUN-09 landed {distinct} {signal}, more than expected {expected}")
    return out + findings, 1 if findings else 0


def self_test() -> int:
    base = Path(__file__).resolve().parent / "fixtures" / "count_check"
    cases = [
        ("complete", "spans", 5, 0, None),
        ("complete", "logs", 2, 0, None),
        ("short", "spans", 5, 1, "lost"),
        ("dupes", "spans", 5, 1, "duplicate"),
        ("complete", "spans", 6, 1, "lost"),
    ]
    for name, signal, expected, want_rc, want_text in cases:
        lines, rc = check([str(base / name)], signal, expected, False)
        text = "\n".join(lines)
        if rc != want_rc or (want_text and want_text not in text):
            print(
                f"self-test FAILED on {name} {signal} expected={expected}: rc {rc}\n{text}",
                file=sys.stderr,
            )
            return 1
    if check([str(base / "nothing-here")], "spans", None, False)[1] != 2:
        print("self-test FAILED: a missing path must exit 2", file=sys.stderr)
        return 1
    print("self-test ok")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Distinct span or log record count in OTLP JSON lines (TEL-RUN-09)."
    )
    parser.add_argument("paths", nargs="*")
    parser.add_argument("--signal", choices=("spans", "logs"), default="spans")
    parser.add_argument("--expected", type=int)
    parser.add_argument(
        "--at-least", action="store_true", help="more than --expected is not a finding"
    )
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    if not args.paths:
        print("error: give a file or directory", file=sys.stderr)
        return 2
    lines, rc = check(args.paths, args.signal, args.expected, args.at_least)
    print("\n".join(lines), file=sys.stderr if rc == 2 else sys.stdout)
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
