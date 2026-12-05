#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Exit-budget check for a tool that exports telemetry (TEL-RUN-01, 02, 03).

Runs one command several times with telemetry off, then armed against a
black-hole listener (accepts, never answers) and against a refused port. With the
endpoint dead, the armed runs must match the off runs on exit code and stdout,
add no stderr, and add at most budget + margin of median wall time.

    python3 -I exit_budget.py [--budget-ms 500] [--margin-ms 250] [--runs 3]
        [--tool-var NAME] [--off-env KEY=VALUE]... [--arm-env KEY=VALUE]... [--kill-after-s 30] -- CMD [ARG...]
    python3 -I exit_budget.py --self-test

--tool-var NAME is shorthand for --off-env NAME=0 --arm-env NAME=1. --off-env adds to the baseline
switches (OTEL_SDK_DISABLED=true is always set). --arm-env sets what arms the tool (its own variable).
OTEL_EXPORTER_OTLP_ENDPOINT is removed from the baseline and set to the dead
endpoint for the armed runs.

Exit codes: 0 clean, 1 findings, 2 usage error.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import socket
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path

ENDPOINT = "OTEL_EXPORTER_OTLP_ENDPOINT"


class BlackHole:
    """A listener that accepts connections and never reads or answers."""

    def __init__(self) -> None:
        self.sock = socket.socket()
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(64)
        self.port = self.sock.getsockname()[1]
        self.held: list[socket.socket] = []
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            try:
                self.held.append(self.sock.accept()[0])
            except OSError:
                return

    def close(self) -> None:
        self.sock.close()
        for conn in self.held:
            conn.close()


def refused_port() -> int:
    """A port that was free a moment ago: nothing listens, connect is refused."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


class CannotRun(Exception):
    """The command could not be started: a usage error, exit 2."""


def parse_pairs(items: list[str]) -> dict[str, str]:
    out = {}
    for item in items:
        key, sep, value = item.partition("=")
        if not sep or not key:
            raise ValueError(f"expected KEY=VALUE, got {item!r}")
        out[key] = value
    return out


def run_once(
    cmd: list[str], env: dict[str, str], kill_after_s: float
) -> tuple[int, bytes, bytes, float]:
    start = time.monotonic()
    try:
        done = subprocess.run(  # noqa: S603
            cmd,
            env=env,
            capture_output=True,
            timeout=kill_after_s,
            stdin=subprocess.DEVNULL,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        return -9, exc.stdout or b"", exc.stderr or b"", time.monotonic() - start
    except OSError as exc:
        raise CannotRun(f"cannot run {cmd[0]}: {exc}") from exc
    return done.returncode, done.stdout, done.stderr, time.monotonic() - start


def measure(cmd: list[str], env: dict[str, str], runs: int, kill_after_s: float) -> dict:
    results = [run_once(cmd, env, kill_after_s) for _ in range(runs)]
    return {
        "codes": [r[0] for r in results],
        "stdout": [r[1] for r in results],
        "stderr": [r[2] for r in results],
        "median_ms": statistics.median(r[3] for r in results) * 1000,
    }


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()[:12]


def check(cmd: list[str], args: argparse.Namespace) -> list[str]:
    runs, kill_after_s = args.runs, args.kill_after_s
    base = {k: v for k, v in os.environ.items() if not k.startswith("OTEL_")}
    base.update({"NO_PROXY": "127.0.0.1", "no_proxy": "127.0.0.1"})
    off = measure(cmd, {**base, **args.off_env}, runs, kill_after_s)
    off_out, off_err, off_code = off["stdout"][0], off["stderr"][0], off["codes"][0]
    findings = []
    if len(set(off["codes"])) > 1 or len({digest(o) for o in off["stdout"]}) > 1:
        findings.append(
            "TEL-RUN-03 baseline: the off runs differ in exit code or stdout; the command is not deterministic"
        )
    hole = BlackHole()
    targets = [
        ("black hole", f"http://127.0.0.1:{hole.port}"),
        ("refused port", f"http://127.0.0.1:{refused_port()}"),
    ]
    try:
        for label, url in targets:
            on = measure(cmd, {**base, **args.arm_env, ENDPOINT: url}, runs, kill_after_s)
            added = on["median_ms"] - off["median_ms"]
            print(
                f"{label}: off {off['median_ms']:.0f} ms, armed {on['median_ms']:.0f} ms ({added:+.0f})",
                file=sys.stderr,
            )
            if any(code != off_code for code in on["codes"]):
                findings.append(
                    f"TEL-RUN-03 {label}: exit code {off_code} off, {sorted(set(on['codes']))} armed"
                )
            if any(out != off_out for out in on["stdout"]):
                findings.append(
                    f"TEL-RUN-03 {label}: stdout differs from the off run ({digest(off_out)} off, {digest(on['stdout'][0])} armed)"
                )
            grown = max(len(err) for err in on["stderr"]) - len(off_err)
            if grown > args.allow_stderr_bytes:
                findings.append(
                    f"TEL-RUN-03 {label}: stderr grew by {grown} bytes with no debug switch"
                )
            if added > args.budget_ms + args.margin_ms:
                findings.append(
                    f"TEL-RUN-01/02 {label}: median wall time +{added:.0f} ms, over budget {args.budget_ms} + margin {args.margin_ms}"
                )
        if not hole.held:
            findings.append(
                "TEL-RUN-03 positive control: the tool never connected to the endpoint; arm it with --tool-var or --arm-env"
            )
    finally:
        hole.close()
    return findings


def self_test() -> int:
    fixtures = Path(__file__).resolve().parent / "fixtures" / "exit_budget"
    common = [
        "--budget-ms",
        "200",
        "--margin-ms",
        "400",
        "--runs",
        "3",
        "--off-env",
        "SAMPLE_TELEMETRY=0",
        "--arm-env",
        "SAMPLE_TELEMETRY=1",
        "--kill-after-s",
        "10",
    ]
    cases = [
        ("bounded_tool.py", 0, None),
        ("hanging_tool.py", 1, "TEL-RUN-01/02"),
        ("stdout_leak_tool.py", 1, "stdout differs"),
        ("silent_tool.py", 1, "positive control"),
    ]
    for name, want_rc, want_text in cases:
        proc = subprocess.run(  # noqa: S603
            [
                sys.executable,
                "-I",
                __file__,
                *common,
                "--",
                sys.executable,
                "-I",
                str(fixtures / name),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != want_rc or (want_text and want_text not in proc.stdout):
            print(
                f"self-test FAILED on {name}: rc {proc.returncode}\n{proc.stdout}{proc.stderr}",
                file=sys.stderr,
            )
            return 1
    print("self-test ok")
    return 0


def main(argv: list[str]) -> int:
    if "--self-test" in argv:
        return self_test()
    if "--" not in argv and not {"-h", "--help"} & set(argv):
        print("error: put the command after --", file=sys.stderr)
        return 2
    split = argv.index("--") if "--" in argv else len(argv)
    parser = argparse.ArgumentParser(
        description="Dead-endpoint exit budget check (TEL-RUN-01, 02, 03)."
    )
    parser.add_argument("--budget-ms", type=int, default=500)
    parser.add_argument("--margin-ms", type=int, default=250)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--off-env", action="append", default=[])
    parser.add_argument("--arm-env", action="append", default=[])
    parser.add_argument(
        "--tool-var", help="the tool's own variable: 0 in the baseline, 1 when armed"
    )
    parser.add_argument(
        "--self-test", action="store_true", help="run the bundled fixtures and exit"
    )
    parser.add_argument("--kill-after-s", type=float, default=30.0)
    parser.add_argument("--allow-stderr-bytes", type=int, default=0)
    args = parser.parse_args(argv[:split])
    cmd = argv[split + 1 :]
    if not cmd or args.runs < 1:
        print("error: need a command and --runs >= 1", file=sys.stderr)
        return 2
    try:
        off_env = {"OTEL_SDK_DISABLED": "true", **parse_pairs(args.off_env)}
        arm_env = parse_pairs(args.arm_env)
        if args.tool_var:
            off_env.setdefault(args.tool_var, "0")
            arm_env.setdefault(args.tool_var, "1")
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    args.off_env, args.arm_env = off_env, arm_env
    try:
        findings = check(cmd, args)
    except CannotRun as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    for line in findings:
        print(line)
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
