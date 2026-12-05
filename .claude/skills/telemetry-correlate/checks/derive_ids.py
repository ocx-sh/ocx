#!/usr/bin/env python3
"""Derive CI trace and span ids, and check the GitHub step template against them.

Usage:
  derive_ids.py github RUN_ID ATTEMPT [CHECK_RUN_ID]   print trace, root, job and queue ids
  derive_ids.py circleci WORKFLOW_ID                   print the TEL-CI-13 trace and root ids
  derive_ids.py azure COLLECTION_URI BUILD_ID          print the TEL-CI-13 trace and root ids
  derive_ids.py batch RUN_ID ATTEMPT                   print the TEL-CI-15 trace id of one scheduler attempt
  derive_ids.py --self-test                            check the formulas against vectors.json
  derive_ids.py --check-script FILE                    run the step template per vectors.json case

Exit 0 clean, 1 on a mismatch, 2 on a bad call. Python 3.11, standard library only.
The GitHub vectors are the receiver's own golden-file ids, never computed here.
"""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

VECTORS = Path(__file__).resolve().parent / "fixtures" / "derive_ids" / "vectors.json"
PREFIX = {"circleci": "circleci", "azure": "azdo"}


def sha(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()


def github(ci_run_id: int, attempt: int, ci_check_run_id: int | None = None) -> dict[str, str]:
    """The githubreceiver formula, contrib v0.166.0: decimal run id and attempt, no separator."""
    ids = {
        "trace_id": sha(f"{ci_run_id}{attempt}t")[:32],
        "root_span_id": sha(f"{ci_run_id}{attempt}s")[16:32],
    }
    if ci_check_run_id is not None:
        ids["job_span_id"] = sha(f"{ci_check_run_id}-j")[16:32]
        ids["queue_span_id"] = sha(f"{ci_check_run_id}-q")[16:32]
    return ids


def step_span_id(ci_check_run_id: int, step_name: str) -> str:
    return sha(f"{ci_check_run_id}-{step_name}-s")[16:32]


def project(prefix: str, *parts: str) -> dict[str, str]:
    """TEL-CI-13, a project formula (circleci, azdo): no receiver exists to join."""
    seed = ":".join((prefix, *parts))
    return {"trace_id": sha(seed + "t")[:32], "root_span_id": sha(seed + "s")[16:32]}


def batch(run_id: str, attempt: int) -> dict[str, str]:
    """TEL-CI-15, a project proposal: trace id of attempt N from the scheduler's stable run id."""
    return {"trace_id": sha(f"batch:{run_id}:{attempt}t")[:32]}


def load_vectors() -> dict:
    return json.loads(VECTORS.read_text())


def expect(failures: list[str], label: str, got: object, want: object) -> None:
    if got != want:
        failures.append(f"{label}: got {got!r}, want {want!r}")


def self_test() -> list[str]:
    failures: list[str] = []
    vec = load_vectors()
    src = vec["source"]
    if not (src.get("tag") and src.get("fetched") and src.get("files")):
        failures.append("vectors.json: source needs tag, fetched and files")
    for v in vec["receiver_vectors"] + vec["project_vectors"]:
        name = v["name"]
        if v.get("provider") == "batch":
            got = batch(v["args"][0], int(v["args"][1]))
        elif v.get("provider") in PREFIX:
            got = project(PREFIX[v["provider"]], *v["args"])
        elif "ci_run_id" in v:
            got = github(v["ci_run_id"], v["attempt"])
        else:
            got = github(0, 0, v["ci_check_run_id"])
            for step, want in v.get("step_span_ids", {}).items():
                expect(
                    failures,
                    f"{name} step {step!r}",
                    step_span_id(v["ci_check_run_id"], step),
                    want,
                )
        for key in ("trace_id", "root_span_id", "job_span_id", "queue_span_id"):
            if key in v:
                expect(failures, f"{name} {key}", got.get(key), v[key])
    # No separator: two different (run, attempt) pairs hash alike, hence one tenant per GitHub instance.
    expect(
        failures,
        "separator collision",
        github(1234567890, 12)["trace_id"],
        github(12345678901, 2)["trace_id"],
    )
    return failures


def parse_env_file(path: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    for line in path.read_text().splitlines():
        key, sep, value = line.partition("=")
        if sep:
            out[key] = value
    return out


def check_script(script: Path) -> list[str]:
    failures: list[str] = []
    bash = shutil.which("bash")
    if bash is None:
        return ["bash is not on PATH, the template cannot run"]
    for case in load_vectors()["script_cases"]:
        name = case["name"]
        with tempfile.TemporaryDirectory() as tmp:
            gh_env = Path(tmp) / "github_env"
            gh_env.write_text("")
            env = {
                "PATH": os.environ.get("PATH", ""),
                "HOME": tmp,
                "GITHUB_ENV": str(gh_env),
                **case["env"],
            }
            try:
                # The script under test is the operator's own file, run with a minimal environment.
                proc = subprocess.run(  # noqa: S603
                    [bash, str(script)],
                    env=env,
                    capture_output=True,
                    text=True,
                    timeout=30,
                    check=False,
                )
            except (OSError, subprocess.TimeoutExpired) as exc:
                failures.append(f"{name}: could not run the script: {exc}")
                continue
            written = parse_env_file(gh_env)
            raw = gh_env.read_text()
        expect(failures, f"{name}: exit code", proc.returncode, 0)
        want_tp = case["expect_traceparent"]
        expect(failures, f"{name}: TRACEPARENT", written.get("TRACEPARENT"), want_tp)
        if want_tp is None:
            expect(failures, f"{name}: variables written", sorted(written), [])
        else:
            expect(
                failures,
                f"{name}: sampler",
                written.get("OTEL_TRACES_SAMPLER"),
                "parentbased_always_on",
            )
        for piece in case["expect_resource"]:
            if piece not in written.get("OTEL_RESOURCE_ATTRIBUTES", ""):
                failures.append(f"{name}: OTEL_RESOURCE_ATTRIBUTES lacks {piece!r}")
        # Headers are credentials (TEL-CORR-06): none may reach the env file, stdout or stderr.
        if "CANARY" in raw + proc.stdout + proc.stderr or any("HEADERS" in k for k in written):
            failures.append(f"{name}: an exporter header reached the env file or the log")
    return failures


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument(
        "--self-test", action="store_true", help="check the formulas against vectors.json"
    )
    ap.add_argument(
        "--check-script", metavar="FILE", help="run the GitHub step template and compare"
    )
    ap.add_argument("derive", nargs="*", help="github|circleci|azure|batch and its arguments")
    args = ap.parse_args(argv)
    compared: list[str] = []
    try:
        if args.self_test:
            failures = self_test()
        elif args.check_script:
            failures = check_script(Path(args.check_script))
            compared = [c["name"] for c in load_vectors()["script_cases"]]
        elif args.derive:
            provider, *rest = args.derive
            if provider == "github" and len(rest) in (2, 3):
                ids = github(*(int(x) for x in rest))
            elif provider == "batch" and len(rest) == 2:
                ids = batch(rest[0], int(rest[1]))
            elif provider in PREFIX and len(rest) == (1 if provider == "circleci" else 2):
                ids = project(PREFIX[provider], *rest)
            else:
                ap.error("bad provider or argument count")
            for key, value in ids.items():
                print(f"{key}={value}")
            return 0
        else:
            ap.error("give --self-test, --check-script FILE or a provider")
    except (OSError, ValueError, KeyError) as exc:
        print(f"derive_ids: {exc}", file=sys.stderr)
        return 2
    for line in failures:
        print(f"FAIL {line}")
    if not failures:
        print(f"ok: {'; '.join(compared)}" if compared else "ok")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
