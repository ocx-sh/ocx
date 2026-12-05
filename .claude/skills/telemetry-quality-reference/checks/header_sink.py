#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Run a command against a local HTTP sink and check the User-Agent of every request.

Enforces TEL-USE-15.

The sink listens on loopback and answers 200 to any method. Its URL is passed to
the command in the variable named by --url-var, so the tool's ordinary product
requests (download, API call) land here. Each --env KEY=VALUE is added to the
command's environment (put the tool's off switch there). The run fails when no
request arrives (nothing was checked), or when any User-Agent header or any
header named in --forbid-header is present with a value that does not
fully match --expect, the documented minimum.

Usage:
header_sink.py --url-var NAME --expect REGEX [--env KEY=VALUE ...]
[--forbid-header NAME ...] [--timeout SECONDS] -- COMMAND [ARGS ...]
header_sink.py --self-test

Exit 0 clean, 1 on findings, 2 on bad usage.
"""

import argparse
import http.server
import os
import re
import subprocess
import sys
import threading


def run(url_var, expect, envs, forbid, timeout, command):  # noqa: PLR0913, PLR0917
    seen = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def handle_any(self):
            seen.append({k.lower(): v for k, v in self.headers.items()})
            self.send_response(200)
            self.send_header("Content-Length", "0")
            self.end_headers()

        do_GET = do_POST = do_PUT = do_HEAD = do_DELETE = handle_any

        def log_message(self, *args):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = dict(os.environ)
    env[url_var] = f"http://127.0.0.1:{server.server_address[1]}"
    for item in envs:
        key, _, value = item.partition("=")
        env[key] = value
    try:
        subprocess.run(command, env=env, timeout=timeout, capture_output=True, check=False)  # noqa: S603
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(f"header_sink.py: cannot run the command: {exc}", file=sys.stderr)
        return 2
    finally:
        server.shutdown()
    findings = []
    if not seen:
        findings.append("no request reached the sink: nothing was checked")
    pattern = re.compile(expect)
    for headers in seen:
        for name in ["user-agent"] + [h.lower() for h in forbid]:
            value = headers.get(name)
            if value is not None and not pattern.fullmatch(value):
                findings.append(f"{name}: {value}")
    for line in findings:
        print(line)
    return 1 if findings else 0


def self_test():
    def child(ua):
        code = (
            "import os,urllib.request;"
            f"r=urllib.request.Request(os.environ['SINK'],headers={{'User-Agent':{ua!r},'X-Agent':'claude'}});"
            "urllib.request.urlopen(r).read()"
        )
        return [sys.executable, "-I", "-c", code]

    cases = [
        ("tool/1.2", r"tool/[0-9.]+", [], child("tool/1.2"), 0),
        ("extra field", r"tool/[0-9.]+", [], child("tool/1.2; torch/2.0"), 1),
        ("forbidden header", r"tool/[0-9.]+", ["X-Agent"], child("tool/1.2"), 1),
        ("no request", r"tool/[0-9.]+", [], [sys.executable, "-I", "-c", "pass"], 1),
    ]
    for name, expect, forbid, command, want in cases:
        got = run("SINK", expect, [], forbid, 20, command)
        if got != want:
            print(f"self-test FAILED on {name}: rc {got}, want {want}", file=sys.stderr)
            return 1
    if run("SINK", "x", [], [], 5, ["/nonexistent/binary"]) != 2:
        print("self-test FAILED: a missing command must exit 2", file=sys.stderr)
        return 1
    print("self-test ok")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--url-var")
    parser.add_argument("--expect")
    parser.add_argument("--env", action="append", default=[], metavar="KEY=VALUE")
    parser.add_argument("--forbid-header", action="append", default=[], metavar="NAME")
    parser.add_argument("--timeout", type=float, default=30.0)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("command", nargs="*")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    if not (args.url_var and args.expect and args.command):
        parser.error("--url-var, --expect and a command after -- are required")
    return run(args.url_var, args.expect, args.env, args.forbid_header, args.timeout, args.command)


if __name__ == "__main__":
    sys.exit(main())
