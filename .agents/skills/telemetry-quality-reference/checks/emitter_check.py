#!/usr/bin/env python3
"""Check the shell and PowerShell span emitters against TEL-SH-01..07 and TEL-PSH-01..04.

Runtime rows source ../templates/otel-span.sh under each of sh, bash, dash and busybox sh found
on PATH (always under `set -eu`) and run otel-span.ps1 under pwsh when found, against an inline
OTLP sink, a black-hole socket and a closed port. The "armed" row is the positive control.

Usage: python3 -I emitter_check.py [--sh FILE] [--ps1 FILE] | --self-test (exit 0 clean, 1 findings,
2 usage). Without pwsh the PowerShell runtime rows print "did not run: pwsh absent".
"""

import argparse
import http.server
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
TEMPLATES, FIXTURES = HERE.parent / "templates", HERE / "fixtures" / "emitter_check"
T, S = "ab" * 16, "cd" * 8
GOOD = f"00-{T}-{S}-01"
MALFORMED = [f"00-{T.upper()}-{S}-01", f"00-{'0' * 32}-{S}-01", f"00-{T}-{'0' * 16}-01"]
MALFORMED += [f"ff-{T}-{S}-01", GOOD + "-00", "garbage"]  # grammar, version, five fields
SPEC = re.compile(
    r"OTEL_(EXPORTER_OTLP_(TRACES_)?(ENDPOINT|HEADERS)|SERVICE_NAME|RESOURCE_ATTRIBUTES"
    r"|SDK_DISABLED|TRACES_EXPORTER)"
)
SH_SCRIPT = (
    'set -eu; . "$1"; otel_begin; echo "in=${TRACEPARENT-unset}"; otel_end t 1; '
    'echo "out=${TRACEPARENT-unset}"; echo done'
)
PS_SCRIPT = (  # an unset TRACEPARENT prints as empty
    "$ErrorActionPreference = 'Stop'; . '{path}'; $s = Start-OtelSpan -Name 't'; "
    "'in=' + $env:TRACEPARENT; Stop-OtelSpan -Span $s -Status 1; 'out=' + $env:TRACEPARENT; 'done'"
)
RIDS = {(0, 0): "TEL-SH-01", (0, 1): "TEL-SH-05", (1, 0): "TEL-PSH-02", (1, 1): "TEL-PSH-01"}
SHELLS = [("sh", ["sh"]), ("bash", ["bash"]), ("dash", ["dash"]), ("busybox", ["busybox", "sh"])]


class Sink:
    """Inline OTLP/HTTP receiver: keeps the request bodies and each Authorization header."""

    def __init__(self):
        self.bodies, self.headers, sink = [], [], self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
                sink.bodies.append(raw)
                sink.headers.append(self.headers.get("Authorization"))
                self.send_response(200)
                self.end_headers()

            def log_message(self, *_args):
                pass

        self.srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.srv.server_address[1]
        threading.Thread(
            target=self.srv.serve_forever, kwargs={"poll_interval": 0.01}, daemon=True
        ).start()

    def spans(self):
        rs = [r for b in self.bodies for r in json.loads(b)["resourceSpans"]]
        return [s for r in rs for ss in r["scopeSpans"] for s in ss["spans"]]


def sh_cmd(argv, script, *args):
    """argv is the shell command plus its $0 label last: sh -c SCRIPT LABEL ARGS."""
    return [*argv[:-1], "-c", script, argv[-1], *map(str, args)]


def run(cmd, env):
    return subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=60, check=False)  # noqa: S603


def cases():
    yield "armed", "emit", {}, "sink", {"n": 1, "root": 1}
    yield "inherit", "parent", {"TRACEPARENT": GOOD}, "sink", {"n": 1, "inherit": 1}
    yield (
        "ignore",
        "parent",
        {"TRACEPARENT": GOOD, "TELSPAN_IGNORE_ENV": "1"},
        "sink",
        {"n": 1, "root": 1},
    )
    for i, tp in enumerate(MALFORMED):
        yield f"malformed{i}", "parent", {"TRACEPARENT": tp}, "sink", {"n": 1, "root": 1}
    yield "unsampled", "parent", {"TRACEPARENT": GOOD[:-2] + "00"}, "sink", {"n": 0}
    for v in ("TRUE", "True", "true"):
        yield f"killswitch-{v}", "emit", {"OTEL_SDK_DISABLED": v}, "sink", {"n": 0, "quiet": 1}
    yield "killswitch-none", "emit", {"OTEL_TRACES_EXPORTER": "none"}, "sink", {"n": 0, "quiet": 1}
    yield "no-endpoint", "emit", {}, "none", {"n": 0}
    yield "refused", "emit", {}, "refused", {"n": 0}
    yield "blackhole", "emit", {}, "hole", {"n": 0, "max_s": 4.0}


def run_case(runner, argv, path, case, base):
    name, fam, extra, kind, ex = case
    ps = runner == "pwsh"
    rid = RIDS[ps, fam == "parent"]
    finds, sink = [], Sink()

    def bad(msg, r=rid):
        finds.append((r, name, f"{runner} {name}: {msg}"))

    with tempfile.TemporaryDirectory() as tmp:
        env = {**base, "TMPDIR": tmp, "HOME": tmp, **extra}
        if kind == "sink":
            env["OTEL_EXPORTER_OTLP_ENDPOINT"] = f"http://127.0.0.1:{sink.port}"
            env["OTEL_EXPORTER_OTLP_HEADERS"] = "authorization=Bearer s3cret"
        elif kind in ("hole", "refused"):
            hole = socket.create_server(("127.0.0.1", 0))  # listens, never reads
            env["OTEL_EXPORTER_OTLP_ENDPOINT"] = f"http://127.0.0.1:{hole.getsockname()[1]}"
            if kind == "refused":
                hole.close()
        elif not ps:  # a curl stub proves no process was started
            stub = Path(tmp, "bin", "curl")
            stub.parent.mkdir()
            stub.write_text(f"#!/bin/sh\necho called >> '{tmp}/curl.log'\n")
            stub.chmod(0o755)
            env["PATH"] = f"{tmp}/bin:{env['PATH']}"
        cmd = [*argv, PS_SCRIPT.format(path=path)] if ps else sh_cmd(argv, SH_SCRIPT, path)
        t0 = time.monotonic()
        p = run(cmd, env)
        took = time.monotonic() - t0
        if Path(tmp, "curl.log").exists():
            bad("curl started without an endpoint")
    vals = {k: v or "unset" for k, _, v in (ln.partition("=") for ln in p.stdout.splitlines())}
    spans = sink.spans()
    sink.srv.shutdown()
    pre = extra.get("TRACEPARENT", "unset")
    if p.returncode != 0 or "done" not in p.stdout:
        bad(f"caller did not survive (rc {p.returncode}): {p.stderr.strip()[:100]}")
    if len(spans) != ex["n"]:
        bad(f"expected {ex['n']} exported span(s), the sink holds {len(spans)}")
    if vals.get("out") != pre:
        bad(f"TRACEPARENT after the span is {vals.get('out')!r}, the caller had {pre!r}")
    if ex.get("quiet") and vals.get("in") != pre:
        bad("TRACEPARENT changed while the emitter is switched off")
    if took > ex.get("max_s", 30):
        bad(f"took {took:.1f} s against a dead endpoint, the bound is {ex['max_s']} s")
    if len(spans) == 1 == ex["n"]:
        s = spans[0]
        if vals.get("in", "").split("-")[1:3] != [s["traceId"], s["spanId"]]:
            bad("TRACEPARENT inside the span does not carry the span's own ids")
        if ex.get("inherit") and (s["traceId"] != "ab" * 16 or s.get("parentSpanId") != "cd" * 8):
            bad("inherited parent not adopted")
        if ex.get("root") and (s.get("parentSpanId") or s["traceId"] in pre.lower()):
            bad("expected a fresh root, got the inherited trace or a parent")
        if name == "armed" and sink.headers != ["Bearer s3cret"]:
            bad(f"the credential reached the sink as {sink.headers!r}")
        a, b = s.get("startTimeUnixNano", ""), s.get("endTimeUnixNano", "")  # the date trap
        if name == "armed" and not (
            len(a) == len(b) == 19 and a.isdigit() and b.isdigit() and b >= a
        ):
            bad(f"timestamps {a!r}, {b!r} are not 19-digit nanoseconds in order", "TEL-SH-04")
    return finds


def id_rows(argv, path, base):
    """TEL-SH-03 (100 ids valid and unique) and TEL-SH-07 (state survives a file; failure paths return 0)."""
    loop = 'set -eu; . "$1"; TELSPAN_IGNORE_ENV=1; for i in $(seq 100); do otel_begin; echo "id=$TRACEPARENT"; done'
    ids = [ln for ln in run(sh_cmd(argv, loop, path), base).stdout.splitlines() if "id=" in ln]
    parts = [i.split("-") for i in ids if re.fullmatch(r"id=00-[0-9a-f]{32}-[0-9a-f]{16}-03", i)]
    closing = 'set -eu; . "$1"; otel_state_read /nonexistent; otel_end t 1; echo survived'
    finds, lab = [], argv[-1]
    if "survived" not in run(sh_cmd(argv, closing, path), base).stdout:
        finds.append(
            (
                "TEL-SH-07",
                "closing",
                f"{lab}: set -eu caller died on state_read of a missing file or end without begin",
            )
        )
    if len(parts) != 100 or len({p[1] for p in parts}) != 100 or len({p[2] for p in parts}) != 100:
        finds.append(("TEL-SH-03", "ids", f"{lab}: 100 minted ids are not all valid and unique"))
    with tempfile.TemporaryDirectory() as tmp:
        state = (
            'set -eu; . "$1"; otel_begin; s=$_telspan_span; otel_state_write "$2"; _telspan_span=; '
        )
        state += 'otel_state_read "$2"; [ "$_telspan_span" = "$s" ] && echo same'
        if "same" not in run(sh_cmd(argv, state, path, f"{tmp}/s"), base).stdout:
            finds.append(("TEL-SH-07", "state", f"{argv[-1]}: span id lost through the state file"))
    return finds


def static(path, ps):
    text = path.read_text(encoding="utf-8")
    lines = text.replace(("`" if ps else "\\") + "\n", " ").splitlines()
    code = [ln for ln in lines if not ln.lstrip().startswith("#")]
    pre, name, finds = ("TEL-PSH" if ps else "TEL-SH"), path.name, []

    def hit(rid, tag, msg):
        finds.append((rid, tag, f"{name}: {msg}"))

    for tok in sorted(set(re.findall(r"OTEL_[A-Z0-9_]+", text))):
        if not SPEC.fullmatch(tok):
            hit(f"{pre}-01", "internal-name", f"{tok} is not a spec variable, use _telspan_*")
    for ln in code:
        if ps and "-ceq" in ln:
            hit("TEL-PSH-02", "ceq", "-ceq makes the kill switch case-sensitive")
        if ps and re.search(r"(^|\s)-(i|not|inot)?match\s.*(0-9a-f|a-f0-9)", ln, re.IGNORECASE):
            hit("TEL-PSH-01", "match-id", "-match on the id grammar, use -cmatch")
        if ps and "Invoke-RestMethod" in ln and not re.search(r"-TimeoutSec +[1-5]\b", ln):
            hit("TEL-PSH-02", "timeout", "export call without a literal -TimeoutSec 1 to 5")
        if not ps and re.search(r"\bcurl\b.*(^|\s)(-H|--header)(\s|=|$)", ln):
            hit("TEL-SH-02", "argv-header", f"a header travels in curl argv: {ln.strip()[:50]}")
    if ps and "v1/traces" in text and "OTEL_SDK_DISABLED" not in text:
        hit("TEL-PSH-02", "no-killswitch", "no OTEL_SDK_DISABLED check")
    return finds


def check(sh, ps1, shells):
    finds, base, ran = static(sh, False) + static(ps1, True), {"PATH": os.environ["PATH"]}, []
    for label, argv in shells:
        if shutil.which(argv[0]):
            ran.append(label)
            full = [*argv, label]
            finds += [f for case in cases() for f in run_case(label, full, sh, case, base)]
            finds += id_rows(full, sh, base)
    print("ran:", ", ".join(ran) or "nothing (no shell found)")
    if shutil.which("pwsh"):
        pw = ["pwsh", "-NoProfile", "-NonInteractive", "-Command"]
        finds += [f for case in cases() for f in run_case("pwsh", pw, ps1, case, base)]
    else:
        print("did not run: pwsh absent")
    return finds


def self_test():
    shipped = check(TEMPLATES / "otel-span.sh", TEMPLATES / "otel-span.ps1", SHELLS)
    fails = [f"shipped: {m}" for _, _, m in shipped]
    tags = {
        t
        for _, t, _ in check(
            FIXTURES / "bad-otel-span.sh", FIXTURES / "bad-otel-span.ps1", SHELLS[:1]
        )
    }
    want = ("argv-header", "internal-name", "killswitch-TRUE", "ceq", "match-id")
    fails += [f"planted defect not caught: {w}" for w in want if w not in tags]
    print(
        "self-test:",
        "ok" if not fails else f"FAILED, {len(fails)} mismatches",
        *fails,
        sep="\n  " if fails else " ",
    )
    return 1 if fails else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--sh", type=Path, default=TEMPLATES / "otel-span.sh")
    ap.add_argument("--ps1", type=Path, default=TEMPLATES / "otel-span.ps1")
    ap.add_argument("--self-test", action="store_true")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    for f in (a.sh, a.ps1):
        if not f.is_file():
            ap.error(f"no such file: {f}")
    finds = check(a.sh, a.ps1, SHELLS)
    print(*(f"{rid} {msg}" for rid, _, msg in finds), sep="\n", end="\n" if finds else "")
    return 1 if finds else 0


if __name__ == "__main__":
    sys.exit(main())
