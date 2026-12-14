#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Refuse a commit that edits the contract baseline outside a rotation.

    scripts/contract_rotation_check.py BASE HEAD

Exit 0: no commit in BASE..HEAD touches `crates/ocx_schema/contract/baseline/`, except a
rotation commit (exact subject, paths only under `baseline/` or the ledger). A merge counts
only for what its resolution changed against every parent.
Exit 1: any other such commit, printed as `sha subject: path` (the baseline paths of a commit
that is no rotation, the foreign paths of a rotation commit). Exit 2: usage error or an
unresolvable SHA. Proofs: scripts/tests/test_contract_rotation_check.py.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

from _git import git

ROOT = Path(__file__).resolve().parents[1]
BASELINE = "crates/ocx_schema/contract/baseline/"
LEDGER = "crates/ocx_schema/contract/ledger.toml"
ROTATION_SUBJECT = re.compile(
    r"^chore\(contract\): rotate the baseline to v\d+\.\d+\.\d+$"
)


def changed_paths(repo: Path, sha: str, *, merge: bool) -> list[str]:
    """Paths the commit itself changed. `-z` keeps a quoted name (non-ASCII, tab) from slipping past."""
    # `--cc` lists a merge only where the result differs from every parent: a clean merge of
    # a branch already checked or already in BASE shows nothing, a hand-edited resolution does.
    mode = ["--cc"] if merge else ["--root"]
    out = git(
        repo, "diff-tree", "-z", "--no-commit-id", "--name-only", "-r", *mode, sha
    )
    return [p for p in out.split("\0") if p]


def findings(repo: Path, base: str, head: str) -> list[str]:
    out: list[str] = []
    for sha in git(repo, "rev-list", f"{base}..{head}").split():
        merge = len(git(repo, "show", "-s", "--format=%P", sha).split()) > 1
        paths = changed_paths(repo, sha, merge=merge)
        if not any(p.startswith(BASELINE) for p in paths):
            continue
        subject = git(repo, "show", "-s", "--format=%s", sha).strip()
        if ROTATION_SUBJECT.match(subject):
            # A rotation may touch the baseline and the ledger; the paths to name are the others.
            offending = [
                p for p in paths if not (p.startswith(BASELINE) or p == LEDGER)
            ]
            if not offending:
                continue
        else:
            offending = [p for p in paths if p.startswith(BASELINE)]
        out.extend(f"{sha[:12]} {subject}: {p}" for p in offending)
    return out


def main(argv: list[str] | None = None, repo: Path = ROOT) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base")
    parser.add_argument("head")
    args = parser.parse_args(argv)  # a usage error exits 2 itself
    try:
        bad = findings(repo, args.base, args.head)
    except (
        SystemExit
    ) as exc:  # _git.git reports a failed git command as SystemExit(message)
        print(exc, file=sys.stderr)
        return 2
    for line in bad:
        print(line)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
