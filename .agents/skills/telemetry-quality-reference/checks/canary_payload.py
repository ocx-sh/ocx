#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Plant canaries where a tool must never export them, then search every exported byte.

Enforces TEL-PRIV-07, 09, 11, plus TEL-PIPE-08 and TEL-BUILD-04 in --files mode.

Live mode runs a command armed at a loopback OTLP sink. It plants a unique canary
in each of: argv (write the literal CANARY_ARGV where an argument goes), an env
secret, a *_PROXY URL, the working directory name, and URL userinfo and query.
Every request the sink receives (request line, headers, body; gzip decoded;
protobuf searched raw) is searched for each canary. A canary present is a
finding. No request received is also a finding: an empty capture proves nothing.

--files mode searches exported files (a file or a directory, .gz decoded) for
canaries you planted yourself (--canary VALUE or --canaries FILE, one per line),
for a tool run through a real Collector with a file exporter.

Usage:
  canary_payload.py [--arm KEY=VALUE ...] [--git-remote] [--write-canaries FILE]
                    [--keep NAME ...] [--timeout SECONDS] -- COMMAND [ARGS ...]
  canary_payload.py --files PATH ... (--canary VALUE ... | --canaries FILE)
  canary_payload.py --self-test

--git-remote also gives the working directory a git origin whose userinfo and
query carry the URL canary (needs git on PATH). POSIX only; Windows and macOS were
not measured. Exit codes: 0 clean, 1 findings, 2 usage.
"""

from __future__ import annotations

import argparse
import contextlib
import gzip
import http.server
import os
import secrets
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

SETTLE_SECONDS = 0.25
CLASSES = ("argv", "env", "proxy", "cwd", "url")


class _Handler(http.server.BaseHTTPRequestHandler):
    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.headers.get("Content-Encoding") == "gzip":
            body = gzip.decompress(body)
        head = f"{self.requestline}\n{self.headers}".encode("utf-8", "surrogateescape")
        with self.server.lock:
            self.server.captured.append(head + b"\n" + body)
        reply = b"{}"
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)

    do_GET = do_PUT = do_POST

    def log_message(self, *args: object) -> None:
        pass


class Sink(http.server.ThreadingHTTPServer):
    """A loopback OTLP sink that keeps every request's bytes."""

    daemon_threads = True

    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), _Handler)
        self.captured: list[bytes] = []
        self.lock = threading.Lock()

    @property
    def endpoint(self) -> str:
        return f"http://127.0.0.1:{self.server_address[1]}"


def search(blobs: list[tuple[str, bytes]], canaries: dict[str, str]) -> list[str]:
    """Return one finding per (canary, blob) hit."""
    findings = []
    for label, blob in blobs:
        findings.extend(
            f"LEAK {name} ({value}) in {label}"
            for name, value in canaries.items()
            if value.encode() in blob
        )
    return findings


def plant(workroot: Path, token: str) -> dict[str, str]:
    names = {c: f"cnry{c}{token}" for c in CLASSES}
    (workroot / f"cnrycwd{token}").mkdir()
    names["cwd"] = f"cnrycwd{token}"
    return names


def live(args: argparse.Namespace) -> int:
    token = secrets.token_hex(6)
    sink = Sink()
    threading.Thread(target=sink.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="canary-") as tmp:
            root = Path(tmp)
            canaries = plant(root, token)
            work, home = root / canaries["cwd"], root / "home"
            home.mkdir()
            url = f"https://user:{canaries['url']}@example.invalid/p?sig={canaries['url']}"
            env = {"PATH": os.environ.get("PATH", ""), "HOME": str(home), "TMPDIR": str(root)}
            env.update({name: os.environ[name] for name in args.keep if name in os.environ})
            env.update(
                SECRET_TOKEN=canaries["env"],
                CANARY_ENV=canaries["env"],
                NO_PROXY="127.0.0.1",
                HTTPS_PROXY=f"http://user:{canaries['proxy']}@127.0.0.1:9/?sig={canaries['proxy']}",
                CANARY_URL=url,
                OTEL_EXPORTER_OTLP_ENDPOINT=sink.endpoint,
            )
            for pair in args.arm:
                key, _, value = pair.partition("=")
                env[key] = value
            if args.git_remote:
                remote = (
                    f"https://user:{canaries['url']}@github.com/acme/repo.git?sig={canaries['url']}"
                )
                for git in (["init", "-q"], ["remote", "add", "origin", remote]):
                    done = subprocess.run(  # noqa: S603
                        ["git", *git],  # noqa: S607
                        cwd=work,
                        env=env,
                        capture_output=True,
                        check=False,
                    )
                    if done.returncode:
                        print("canary_payload.py: git failed or is absent", file=sys.stderr)
                        return 2
            # the tool runs in a temp cwd, so a relative path like ./tool must be made absolute
            words = [
                str(Path(a).resolve()) if "/" in a and Path(a).exists() else a for a in args.args
            ]
            cmd = [a.replace("CANARY_ARGV", canaries["argv"]) for a in words]
            if args.write_canaries:
                Path(args.write_canaries).write_text("\n".join(canaries.values()) + "\n")
            try:
                subprocess.run(  # noqa: S603
                    cmd, env=env, cwd=work, capture_output=True, timeout=args.timeout, check=False
                )
            except (OSError, subprocess.TimeoutExpired) as err:
                print(f"canary_payload.py: cannot run the command: {err}", file=sys.stderr)
                return 2
            time.sleep(SETTLE_SECONDS)
    finally:
        sink.shutdown()
        sink.server_close()
    if not sink.captured:
        print("VACUOUS: no request reached the sink, so no canary could be found. Arm the tool.")
        return 1
    blobs = [(f"request {i + 1}", blob) for i, blob in enumerate(sink.captured)]
    findings = search(blobs, canaries)
    print(f"{len(sink.captured)} request(s) captured")
    print("\n".join(findings) if findings else "no canary found")
    return 1 if findings else 0


def files(args: argparse.Namespace) -> int:
    values = list(args.canary)
    if args.canaries:
        values += [ln.strip() for ln in Path(args.canaries).read_text().splitlines() if ln.strip()]
    if not values:
        print("canary_payload.py: --files needs --canary or --canaries", file=sys.stderr)
        return 2
    paths: list[Path] = []
    for item in args.args:
        path = Path(item)
        paths.extend(sorted(p for p in path.rglob("*") if p.is_file()) if path.is_dir() else [path])
    blobs = []
    for path in paths:
        try:
            data = path.read_bytes()
        except OSError as err:
            print(f"canary_payload.py: {err}", file=sys.stderr)
            return 2
        if path.suffix == ".gz":
            with contextlib.suppress(OSError):  # a .gz name over plain bytes is searched as it is
                data = gzip.decompress(data)
        blobs.append((str(path), data))
    if not any(blob for _, blob in blobs):
        print("VACUOUS: the exported files are empty or missing, so no canary could be found.")
        return 1
    findings = search(blobs, {f"canary{i}": v for i, v in enumerate(values)})
    print(f"{len(blobs)} file(s) searched")
    print("\n".join(findings) if findings else "no canary found")
    return 1 if findings else 0


def self_test(fixture_dir: Path | None = None) -> int:
    fixtures = fixture_dir or Path(__file__).resolve().parent / "fixtures" / "canary_payload"
    problems: list[str] = []

    def run(*extra: str) -> tuple[int, str]:
        done = subprocess.run(  # noqa: S603
            [sys.executable, "-I", str(Path(__file__).resolve()), *extra],
            capture_output=True,
            text=True,
            check=False,
        )
        return done.returncode, done.stdout

    code, out = run(
        "--arm",
        "TOOL_TELEMETRY=1",
        "--",
        sys.executable,
        "-I",
        str(fixtures / "clean_tool.py"),
        "CANARY_ARGV",
    )
    if code != 0 or "no canary found" not in out:
        problems.append(f"clean_tool.py should pass, got {code}: {out.strip()}")
    code, out = run(
        "--arm",
        "TOOL_TELEMETRY=1",
        "--",
        sys.executable,
        "-I",
        str(fixtures / "leaky_tool.py"),
        "CANARY_ARGV",
    )
    if code != 1 or any(f"LEAK {c} " not in out for c in CLASSES):
        problems.append(f"leaky_tool.py should leak every class, got {code}: {out.strip()}")
    code, out = run("--", sys.executable, "-I", str(fixtures / "clean_tool.py"), "CANARY_ARGV")
    if code != 1 or "VACUOUS" not in out:
        problems.append(f"an unarmed tool must be reported as a vacuous capture, got {code}")
    code, out = run("--files", str(fixtures / "leaky.jsonl"), "--canary", "cnryenvdeadbeef0001")
    if code != 1 or "LEAK" not in out:
        problems.append(f"leaky.jsonl should leak, got {code}: {out.strip()}")
    code, out = run("--files", str(fixtures / "clean.jsonl"), "--canary", "cnryenvdeadbeef0001")
    if code != 0:
        problems.append(f"clean.jsonl should pass, got {code}: {out.strip()}")
    code, out = run("--files", str(fixtures / "empty.jsonl"), "--canary", "cnryenvdeadbeef0001")
    if code != 1 or "VACUOUS" not in out:
        problems.append(f"an empty export must be reported as vacuous, got {code}")
    for problem in problems:
        print(f"self-test: {problem}", file=sys.stderr)
    print("self-test: failed" if problems else "self-test: ok")
    return 1 if problems else 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description="Plant canaries and search every exported byte for them.",
        epilog="Exit codes: 0 clean, 1 findings, 2 usage.",
    )
    parser.add_argument("--arm", action="append", default=[], metavar="KEY=VALUE")
    parser.add_argument("--git-remote", action="store_true")
    parser.add_argument("--write-canaries", metavar="FILE")
    parser.add_argument("--keep", action="append", default=[], metavar="NAME")
    parser.add_argument("--timeout", type=float, default=30.0)
    parser.add_argument(
        "--files", action="store_true", help="args are exported files or directories"
    )
    parser.add_argument("--canary", action="append", default=[], metavar="VALUE")
    parser.add_argument("--canaries", metavar="FILE")
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--fixture-dir", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("args", nargs="*", help="the command (after --), or files with --files")
    ns = parser.parse_args(argv)
    if ns.self_test:
        return self_test(ns.fixture_dir)
    if not ns.args:
        print("canary_payload.py: give a command after -- or files with --files", file=sys.stderr)
        return 2
    return files(ns) if ns.files else live(ns)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
