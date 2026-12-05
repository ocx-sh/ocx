#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Fetch the jobs of one GitHub Actions run attempt for ci-github-api.sql.

    python3 -I fetch_jobs.py OWNER/REPO RUN_ID ATTEMPT OUT_DIR

Reads /repos/OWNER/REPO/actions/runs/RUN_ID/attempts/ATTEMPT/jobs through the `gh` CLI (page size 50:
a page of 100 returned HTTP 502 on a large repository as of 2026-12) with retries, and writes
OUT_DIR/RUN_ID.ATTEMPT.jsonl only when the row count equals the API's total_count, so a short read
never lands as data. Exit 0 written, 1 failed or short, 2 usage.
"""

import json
import subprocess
import sys
import time
from pathlib import Path

# fmt: off
KEEP = ("run_id", "id", "name", "run_attempt", "status", "conclusion", "created_at", "started_at", "completed_at")  # GitHub job fields
# fmt: on


def page(repo: str, run: str, attempt: str, number: int) -> dict | None:
    for tries in range(10):
        url = f"repos/{repo}/actions/runs/{run}/attempts/{attempt}/jobs?per_page=50&page={number}"
        done = subprocess.run(["gh", "api", url], capture_output=True, text=True, check=False)  # noqa: S603, S607
        if done.returncode == 0:
            return json.loads(done.stdout)
        time.sleep(1 + tries)
    return None


def main() -> int:
    if len(sys.argv) != 5 or sys.argv[1] in ("-h", "--help"):
        print(__doc__)
        return 0 if sys.argv[1:2] in (["-h"], ["--help"]) else 2
    repo, run, attempt, out = sys.argv[1:]
    rows: list[dict] = []
    number = 1
    while True:
        data = page(repo, run, attempt, number)
        if data is None:
            print(f"FAIL {run} {attempt} page {number}", file=sys.stderr)
            return 1
        rows += data["jobs"]
        if len(rows) >= data["total_count"] or not data["jobs"]:
            break
        number += 1
    if len(rows) != data["total_count"]:
        print(f"SHORT {run} {attempt}", file=sys.stderr)
        return 1
    Path(out).mkdir(parents=True, exist_ok=True)
    lines = (json.dumps({k: j.get(k) for k in KEEP}) + "\n" for j in rows)
    (Path(out) / f"{run}.{attempt}.jsonl").write_text("".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
