#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Run a command under an off-source matrix and count connections to a local OTLP sink.

Enforces TEL-USE-01, 03, 04, 05, 06, 07, 09, 10, 12, 14, 17 and TEL-PRIV-03, 14.

Every row gets a fresh HOME and working directory, a clean environment, and the
sink's address in OTEL_EXPORTER_OTLP_ENDPOINT. The first row is the positive
control: the tool armed with no off source must connect to the sink. If it does
not, every later row would pass for nothing, and the script reports that and
exits 1. Each off row adds one off source beside the arming variable and asserts
zero connections and no new file under HOME (a path matching --allow is exempt).

Usage:
  optout_matrix.py [--var NAME] [--arm-value V] [--signals logs,traces,metrics]
                   [--off KEY=VALUE ...] [--log VALUE] [--allow GLOB ...]
                   [--keep NAME ...] [--timeout SECONDS] -- COMMAND [ARGS ...]
  optout_matrix.py --self-test

  --var       the tool's own telemetry variable (default TOOL_TELEMETRY)
  --arm-value the value that arms it (default 1)
  --signals   signals the tool emits; one OTEL_<SIGNAL>_EXPORTER=none row each
  --off       an extra off source of the tool (offline mode, a managed key)
  --log       the value of the log state; adds a row asserting no connection
  --keep      an environment variable to pass through unchanged (default: PATH only)

Only connections to the sink are seen. A tool with a fixed destination also needs
`strace -f -e trace=connect` on the same runs. POSIX only; Windows and macOS were
not measured.
Exit codes: 0 clean, 1 findings, 2 usage.
"""

from __future__ import annotations

import argparse
import fnmatch
import http.server
import os
import subprocess
import sys
import tempfile
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path

SETTLE_SECONDS = 0.25
TRACEPARENT = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"


class _Handler(http.server.BaseHTTPRequestHandler):
    def do_POST(self) -> None:
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        body = b"{}"
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_PUT = do_POST

    def log_message(self, *args: object) -> None:
        pass


class Sink(http.server.ThreadingHTTPServer):
    """A loopback OTLP sink that counts accepted connections."""

    daemon_threads = True

    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), _Handler)
        self.connections = 0
        self._lock = threading.Lock()

    def get_request(self):
        request = super().get_request()
        with self._lock:
            self.connections += 1
        return request

    @property
    def endpoint(self) -> str:
        return f"http://127.0.0.1:{self.server_address[1]}"


@dataclass
class Row:
    name: str
    env: dict[str, str | None]
    send: bool
    files_ok: bool = False


@dataclass
class Options:
    var: str = "TOOL_TELEMETRY"
    arm_value: str = "1"
    signals: list[str] = field(default_factory=lambda: ["logs"])
    off: list[tuple[str, str]] = field(default_factory=list)
    log_value: str | None = None
    allow: list[str] = field(default_factory=list)
    keep: list[str] = field(default_factory=list)
    timeout: float = 30.0


def build_rows(opts: Options) -> list[Row]:
    var = opts.var
    rows = [
        Row("control: armed, no off source", {}, send=True, files_ok=True),
        Row(f"unarmed: {var} unset, endpoint set", {var: None}, send=False),
        Row(f"unarmed: {var} unset, no endpoint", {var: None, "ENDPOINT": None}, send=False),
        Row("armed, no endpoint", {"ENDPOINT": None}, send=False),
    ]
    for value in ("1", "true", "TRUE", "yes", "on", "garbage"):
        rows.append(Row(f"DO_NOT_TRACK={value}", {"DO_NOT_TRACK": value}, send=False))
    for value in ("0", "false", ""):
        rows.append(
            Row(f"DO_NOT_TRACK={value!r} (no opinion)", {"DO_NOT_TRACK": value}, True, True)
        )
    for value in ("true", "TRUE", "1"):
        rows.append(Row(f"OTEL_SDK_DISABLED={value}", {"OTEL_SDK_DISABLED": value}, send=False))
    for signal in opts.signals:
        key = f"OTEL_{signal.upper()}_EXPORTER"
        rows.append(Row(f"{key}=none", {key: "none"}, send=False))
    for value in ("0", "off", "garbage", "", "\udcff"):
        rows.append(Row(f"{var}={value!a}", {var: value}, send=False))
    rows.append(Row("CI=true, unarmed", {var: None, "CI": "true"}, send=False))
    rows.append(Row("CI=true, armed (tag only, no id file)", {"CI": "true"}, True))
    rows.append(Row("TRACEPARENT set, unarmed", {var: None, "TRACEPARENT": TRACEPARENT}, False))
    rows.extend(Row(f"{key}={value}", {key: value}, send=False) for key, value in opts.off)
    if opts.log_value is not None:
        rows.append(Row(f"{var}={opts.log_value} (log state)", {var: opts.log_value}, send=False))
    return rows


def run_row(row: Row, cmd: list[str], opts: Options, sink: Sink) -> tuple[bool, str]:
    """Run one row. Returns (ok, detail)."""
    with tempfile.TemporaryDirectory(prefix="optout-") as tmp:
        home, work = Path(tmp, "home"), Path(tmp, "work")
        home.mkdir()
        work.mkdir()
        env = {"PATH": os.environ.get("PATH", ""), "HOME": str(home), "TMPDIR": str(work)}
        env.update({"XDG_CONFIG_HOME": f"{home}/c", "XDG_DATA_HOME": f"{home}/d"})
        env.update({"XDG_STATE_HOME": f"{home}/s", "XDG_CACHE_HOME": f"{home}/x"})
        env.update({name: os.environ[name] for name in opts.keep if name in os.environ})
        env["OTEL_EXPORTER_OTLP_ENDPOINT"] = sink.endpoint
        env[opts.var] = opts.arm_value
        for key, value in row.env.items():
            name = "OTEL_EXPORTER_OTLP_ENDPOINT" if key == "ENDPOINT" else key
            if value is None:
                env.pop(name, None)
            else:
                env[name] = value
        before = sink.connections
        try:
            done = subprocess.run(  # noqa: S603
                cmd, env=env, cwd=work, capture_output=True, timeout=opts.timeout, check=False
            )
        except subprocess.TimeoutExpired:
            return False, f"timed out after {opts.timeout}s"
        except OSError as err:
            return False, f"cannot run the command: {err}"
        time.sleep(SETTLE_SECONDS)
        connections = sink.connections - before
        new_files = [
            str(p.relative_to(home))
            for p in sorted(home.rglob("*"))
            if p.is_file()
            and not any(fnmatch.fnmatch(str(p.relative_to(home)), g) for g in opts.allow)
        ]
        detail = f"exit={done.returncode} connections={connections} files={len(new_files)}"
        if row.send and connections == 0:
            return False, f"{detail} (expected a connection)"
        if not row.send and connections:
            return False, f"{detail} (expected none)"
        if not row.files_ok and new_files:
            return False, f"{detail} (new files: {', '.join(new_files[:3])})"
        return True, detail


def run_matrix(cmd: list[str], opts: Options, out: list[str]) -> list[str]:
    """Run every row. Returns the names of failing rows; control failure returns ['control']."""
    failing: list[str] = []
    sink = Sink()
    threading.Thread(target=sink.serve_forever, daemon=True).start()
    try:
        for index, row in enumerate(build_rows(opts)):
            ok, detail = run_row(row, cmd, opts, sink)
            out.append(f"{'PASS' if ok else 'FAIL'}  {row.name}  {detail}")
            if not ok:
                failing.append(row.name)
            if index == 0 and not ok:
                out.append(
                    "VACUOUS: the positive control did not connect, so every off row "
                    "below would pass for nothing. Fix the command or the arming first."
                )
                return ["control"]
    finally:
        sink.shutdown()
        sink.server_close()
    return failing


def self_test(fixture_dir: Path | None = None) -> int:
    fixtures = fixture_dir or Path(__file__).resolve().parent / "fixtures" / "optout_matrix"
    problems: list[str] = []

    def matrix(name: str) -> tuple[list[str], list[str]]:
        out: list[str] = []
        failing = run_matrix([sys.executable, "-I", str(fixtures / name)], Options(), out)
        return failing, out

    failing, out = matrix("good_gate.py")
    if failing:
        problems.append(f"good_gate.py should be clean, failed {failing}")
    if not out or not out[0].startswith("PASS"):
        problems.append("good_gate.py: the positive control did not pass")
    failing, _ = matrix("endpoint_arms.py")
    if not any("unarmed" in name for name in failing):
        problems.append(f"endpoint_arms.py: the endpoint-only row should fail, got {failing}")
    failing, _ = matrix("traceparent_arms.py")
    if "TRACEPARENT set, unarmed" not in failing:
        problems.append(f"traceparent_arms.py: the TRACEPARENT row should fail, got {failing}")
    failing, _ = matrix("dnt_literal.py")
    for name in ("DO_NOT_TRACK=true", "DO_NOT_TRACK=yes", "DO_NOT_TRACK=garbage"):
        if name not in failing:
            problems.append(f"dnt_literal.py: row {name} should fail, got {failing}")
    if "DO_NOT_TRACK=1" in failing:
        problems.append("dnt_literal.py: row DO_NOT_TRACK=1 should pass")
    failing, out = matrix("never_connects.py")
    if failing != ["control"]:
        problems.append(f"never_connects.py: the positive control must fail, got {failing}")
    if not any(line.startswith("VACUOUS") for line in out):
        problems.append("never_connects.py: the vacuous-control message is missing")
    for problem in problems:
        print(f"self-test: {problem}", file=sys.stderr)
    print("self-test: failed" if problems else "self-test: ok")
    return 1 if problems else 0


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run a command under an off-source matrix; zero connections to a local sink.",
        epilog="Exit codes: 0 clean, 1 findings, 2 usage.",
    )
    parser.add_argument("--var", default="TOOL_TELEMETRY")
    parser.add_argument("--arm-value", default="1")
    parser.add_argument("--signals", default="logs", help="comma list of signals the tool emits")
    parser.add_argument("--off", action="append", default=[], metavar="KEY=VALUE")
    parser.add_argument("--log", dest="log_value", metavar="VALUE")
    parser.add_argument("--allow", action="append", default=[], metavar="GLOB")
    parser.add_argument("--keep", action="append", default=[], metavar="NAME")
    parser.add_argument("--timeout", type=float, default=30.0)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--fixture-dir", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("cmd", nargs="*", help="the command, after --")
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    ns = parse_args(argv)
    if ns.self_test:
        return self_test(ns.fixture_dir)
    if not ns.cmd:
        print("optout_matrix.py: give a command after --", file=sys.stderr)
        return 2
    pairs = [tuple(item.split("=", 1)) for item in ns.off]
    if any(len(pair) != 2 for pair in pairs):
        print("optout_matrix.py: --off wants KEY=VALUE", file=sys.stderr)
        return 2
    opts = Options(
        var=ns.var,
        arm_value=ns.arm_value,
        signals=[s for s in ns.signals.split(",") if s],
        off=pairs,
        log_value=ns.log_value,
        allow=ns.allow,
        keep=ns.keep,
        timeout=ns.timeout,
    )
    out: list[str] = []
    # the tool runs in a temp cwd, so a relative path like ./tool must be made absolute here
    cmd = [str(Path(a).resolve()) if "/" in a and Path(a).exists() else a for a in ns.cmd]
    failing = run_matrix(cmd, opts, out)
    print("\n".join(out))
    print(f"{len(failing)} failing row(s)" if failing else "all rows pass")
    return 1 if failing else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
