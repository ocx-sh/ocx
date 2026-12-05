#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Prove that a tool passes trace context to its children and keeps credentials out.

A `stubchild` goes first on PATH and records its environment. The tool runs with
known carrier values and a canary header; it must run `stubchild` (directly or
through a wrapper). Every child it spawns is checked (TEL-CORR-03, 12):
  TEL-CORR-05  TRACESTATE, a BAGGAGE member, OTEL_RESOURCE_ATTRIBUTES and the caller's
               OTEL_SERVICE_NAME reach the child
  TEL-CORR-12  same trace id; the parent span id is the inherited one, or a fresh
               one when the tool traces (--emits-span)
  TEL-CORR-06  no OTLP exporter header and no canary in the child environment, and no
               canary in the tool's own stdout or stderr
  TEL-CORR-04  carrier keys are upper case, one spelling each
Then, with the tool's documented ignore switch on (TEL-CORR-09), the child must not
carry the known trace id. The thread race of TEL-CORR-03 is the rule's static grep.

Usage:
  carrier_continuity.py [options] -- BIN [ARG ...]    (each argument is split with shlex)
  carrier_continuity.py --self-test
Options: --emits-span; --env NAME=VALUE (for example the arming endpoint); --ignore-env
NAME=VALUE or --ignore-arg ARG (the ignore switch, repeatable); --timeout SECONDS (30).
Output: one `TEL-CORR-NN: text` line per finding, then `ran:` or `did not run:` lines.
Exit codes: 0 clean, 1 findings, 2 usage or harness error.
Windows and macOS are not measured: the stub is a POSIX shebang script.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field, replace
from pathlib import Path

TRACE_ID = "0af7651916cd43dd8448eb211c80319c"
SPAN_ID = "b7ad6b7169203331"
CANARY = "CANARY-HDR-7f3a91"
KNOWN = {  # what the caller sets; the child must see these
    "TRACEPARENT": f"00-{TRACE_ID}-{SPAN_ID}-01",
    "TRACESTATE": "vendor=opaque",
    "BAGGAGE": "example.key=v1",
    "OTEL_RESOURCE_ATTRIBUTES": "service.namespace=example",
    "OTEL_SERVICE_NAME": "caller-svc",
}
HEADER_KEYS = tuple(f"OTEL_EXPORTER_OTLP_{s}HEADERS" for s in ("", "TRACES_", "METRICS_", "LOGS_"))
OWNED_PREFIXES = ("OTEL_", "TRACE", "BAGGAGE", "CI_TRACE")  # removed from the inherited env
W3C_RE = re.compile(r"^([0-9a-f]{2})-([0-9a-f]{32})-([0-9a-f]{16})-([0-9a-f]{2})$")
STUB = '#!{python}\nimport json, os\nwith open({out!r}, "a") as fh:\n    fh.write(json.dumps(dict(os.environ)) + "\\n")\n'


@dataclass
class Options:
    emits_span: bool = False
    extra_env: dict[str, str] = field(default_factory=dict)
    ignore_env: dict[str, str] = field(default_factory=dict)
    ignore_args: list[str] = field(default_factory=list)
    timeout: float = 30.0


def parse_traceparent(value: str | None) -> tuple[str, str] | None:
    """Return (trace id, span id) for a valid W3C value, else None."""
    match = W3C_RE.match(value or "")
    if not match:
        return None
    version, trace, span, _flags = match.groups()
    if version == "ff" or set(trace) == {"0"} or set(span) == {"0"}:
        return None
    return trace, span


def run_tool(
    argv: list[str], extra: dict[str, str], stub_dir: Path, timeout: float
) -> tuple[list[dict], str]:
    """Run the tool once; return the environment of every stubchild and its stdout plus stderr."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(OWNED_PREFIXES)}
    env.update(KNOWN)
    env.update(dict.fromkeys(HEADER_KEYS, f"authorization={CANARY}"))
    env.update(extra)
    env["PATH"] = f"{stub_dir}{os.pathsep}{env.get('PATH', os.defpath)}"
    out = stub_dir / "child-env.jsonl"
    out.unlink(missing_ok=True)
    try:
        done = subprocess.run(  # noqa: S603
            argv, env=env, cwd=stub_dir, timeout=timeout, capture_output=True, check=False
        )
    except FileNotFoundError as exc:
        raise SystemExit(f"carrier_continuity.py: cannot run {argv[0]!r}: {exc}") from exc
    except subprocess.TimeoutExpired:
        return [], ""
    streams = done.stdout.decode("utf-8", "replace") + done.stderr.decode("utf-8", "replace")
    lines = out.read_text(encoding="utf-8").splitlines() if out.exists() else []
    return [json.loads(line) for line in lines if line], streams


def check_child(child: dict[str, str], n: int, *, emits_span: bool) -> list[str]:
    """Findings for one child environment under the context-passing contract."""
    tag, found = f"child {n}", []
    for key in child:
        if key.upper() in KNOWN and key != key.upper():
            found.append(f"TEL-CORR-04: {tag} holds the lower-case carrier key {key!r}")
    carrier = parse_traceparent(child.get("TRACEPARENT"))
    if "TRACEPARENT" not in child:
        found.append(f"TEL-CORR-05: {tag} has no TRACEPARENT (scrubbed, or never written)")
    elif carrier is None:
        found.append(f"TEL-CORR-12: {tag} TRACEPARENT is not a valid W3C value")
    elif carrier[0] != TRACE_ID:
        found.append(f"TEL-CORR-12: {tag} trace id {carrier[0]} differs from the input")
    elif emits_span == (carrier[1] == SPAN_ID):
        want = "its own" if emits_span else "the inherited one"
        found.append(f"TEL-CORR-12: {tag} parent span id should be {want} (--emits-span)")
    for key in ("TRACESTATE", "OTEL_SERVICE_NAME"):
        if child.get(key) != KNOWN[key]:
            found.append(f"TEL-CORR-05: {tag} {key} is {child.get(key)!r}, expected {KNOWN[key]!r}")
    for key in ("BAGGAGE", "OTEL_RESOURCE_ATTRIBUTES"):
        if KNOWN[key] not in child.get(key, "").split(","):
            found.append(f"TEL-CORR-05: {tag} {key} lost {KNOWN[key]!r}")
    found.extend(f"TEL-CORR-06: {tag} received {key}" for key in HEADER_KEYS if child.get(key))
    if any(CANARY in value for value in child.values()):
        found.append(f"TEL-CORR-06: {tag} environment carries the header canary")
    return found


def run_check(argv: list[str], opts: Options) -> tuple[list[str], list[str]]:
    """Return (findings, status lines beginning `ran:` or `did not run:`)."""
    findings: list[str] = []
    status: list[str] = []
    with tempfile.TemporaryDirectory(prefix="carrier-continuity-") as tmp:
        stub_dir = Path(tmp)
        stub = stub_dir / "stubchild"
        stub.write_text(STUB.format(python=sys.executable, out=str(stub_dir / "child-env.jsonl")))
        stub.chmod(0o755)
        children, streams = run_tool(argv, opts.extra_env, stub_dir, opts.timeout)
        if CANARY in streams:
            findings.append("TEL-CORR-06: tool stdout or stderr carries the header canary")
        if children:
            for n, child in enumerate(children, 1):
                findings += check_child(child, n, emits_span=opts.emits_span)
            status.append(f"ran: context assertions over {len(children)} child record(s)")
        else:
            findings.append("TEL-CORR-12: the tool never ran stubchild (no child record written)")
        if not (opts.ignore_env or opts.ignore_args):
            status.append("did not run: ignore switch, none given (TEL-CORR-09 is SHOULD)")
            return findings, status
        ignored_argv = [argv[0], *opts.ignore_args, *argv[1:]]
        ignored, _ = run_tool(
            ignored_argv, {**opts.extra_env, **opts.ignore_env}, stub_dir, opts.timeout
        )
        if not ignored:
            findings.append("TEL-CORR-12: the tool never ran stubchild with the ignore switch on")
        for n, child in enumerate(ignored, 1):
            carrier = parse_traceparent(child.get("TRACEPARENT"))
            if carrier and carrier[0] == TRACE_ID:
                findings.append(
                    f"TEL-CORR-09: child {n} still carries the input trace id, switch on"
                )
        status.append("ran: ignore switch")
    return findings, status


def _self_test() -> int:
    fixtures = Path(__file__).resolve().parent / "fixtures" / "carrier_continuity"
    good = [sys.executable, str(fixtures / "good_wrapper.py")]
    bad = lambda name: [sys.executable, str(fixtures / name)]  # noqa: E731
    ign = Options(ignore_env={"EXAMPLE_TRACE_IGNORE_ENV": "1"})
    span = Options(emits_span=True)
    cases: list[tuple[str, list[str], Options, str | None]] = [
        ("good wrapper", good, Options(), None),
        ("ignore switch honoured", good, ign, None),
        ("tool that traces, --emits-span", [*good, "--emit-span"], span, None),
        ("fresh span id without --emits-span", [*good, "--emit-span"], Options(), "TEL-CORR-12"),
        ("inherited span id with --emits-span", good, span, "TEL-CORR-12"),
        ("ignore switch not honoured", [*good, "--no-ignore"], ign, "TEL-CORR-09"),
        ("lower-case key beside the real one", [*good, "--lowercase"], Options(), "TEL-CORR-04"),
        ("tool that spawns nothing", [*good, "--no-spawn"], Options(), "TEL-CORR-12"),
        ("scrubbing wrapper", bad("scrubbing_wrapper.py"), Options(), "TEL-CORR-05"),
        ("header leak wrapper", bad("header_leak_wrapper.py"), Options(), "TEL-CORR-06"),
        (
            "service name forwarded",
            bad("service_name_wrapper.py"),
            Options(),
            "TEL-CORR-05: child 1 OTEL_SERVICE_NAME",
        ),
        (
            "baggage dropped",
            bad("baggage_dropping_wrapper.py"),
            Options(),
            "TEL-CORR-05: child 1 BAGGAGE",
        ),
        (
            "header key leak, no canary",
            bad("header_key_wrapper.py"),
            Options(),
            "TEL-CORR-06: child 1 received",
        ),
        (
            "tool prints the canary",
            bad("logleak_wrapper.py"),
            Options(),
            "TEL-CORR-06: tool stdout",
        ),
    ]
    failures = []
    for name, argv, options, expect in cases:
        findings, _ = run_check(argv, replace(options, timeout=20.0))
        if expect is None and findings:
            failures.append(f"{name}: expected clean, got {findings}")
        elif expect and not any(f.startswith(expect) for f in findings):
            failures.append(f"{name}: expected {expect}, got {findings}")
    if parse_traceparent(KNOWN["TRACEPARENT"]) != (TRACE_ID, SPAN_ID):
        failures.append("parse_traceparent rejected the W3C example")
    for text in (
        None,
        "",
        f"ff-{TRACE_ID}-{SPAN_ID}-01",
        f"00-{'0' * 32}-{SPAN_ID}-01",
        "00-abc-def-01",
    ):
        if parse_traceparent(text) is not None:
            failures.append(f"parse_traceparent accepted {text!r}")
    for failure in failures:
        print(f"self-test FAIL: {failure}", file=sys.stderr)
    if not failures:
        print(f"self-test ok: {len(cases)} fixture cases, parser cases")
    return 1 if failures else 0


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if "--self-test" in args:
        return _self_test()
    parser = argparse.ArgumentParser(
        prog="carrier_continuity.py",
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--emits-span", action="store_true")
    parser.add_argument("--env", action="append", default=[], metavar="NAME=VALUE")
    parser.add_argument("--ignore-env", action="append", default=[], metavar="NAME=VALUE")
    parser.add_argument("--ignore-arg", action="append", default=[], metavar="ARG")
    parser.add_argument("--timeout", type=float, default=30.0)
    parser.add_argument("command", nargs="*", help="after `--`: BIN [ARG ...]")
    opts = parser.parse_args(args)
    command = [part for item in opts.command for part in shlex.split(item)]
    if not command:
        parser.error("give the command after `--`")
    pairs = {}
    for label, items in (("env", opts.env), ("ignore-env", opts.ignore_env)):
        name_value = [item.partition("=") for item in items]
        if any(not sep or not name for name, sep, _ in name_value):
            parser.error(f"--{label} wants NAME=VALUE")
        pairs[label] = {name: value for name, _, value in name_value}
    findings, status = run_check(
        command,
        Options(opts.emits_span, pairs["env"], pairs["ignore-env"], opts.ignore_arg, opts.timeout),
    )
    print("\n".join(findings + status))
    return 1 if findings else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SystemExit as exc:
        if isinstance(exc.code, str):
            print(exc.code, file=sys.stderr)
            sys.exit(2)
        raise
