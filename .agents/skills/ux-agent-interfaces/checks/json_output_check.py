#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Machine-output checks for a CLI (UX-AGENT-01, 02, 03, 04, 09, 11, 14).

Runs the CLI in machine mode over a success, a not-found and a usage case, each
twice (format flag before and after the subcommand), with stdin closed and
NO_COLOR=1, and checks what an agent would parse.

Usage:
  json_output_check.py [--success ARGS] [--not-found ARGS] [--usage ARGS]
      [--format-flag "--format json"] [--alias-flag --json] [--timeout SECONDS]
      [--classes a,b,c] [--rust-cli04] [--legacy-code] [--sentinel TEXT]
      [--must-only] -- CLI...
  json_output_check.py --self-test

  ARGS         the subcommand and its arguments as one quoted string, without the
               format flag. Example: --not-found 'describe nope/x'
  CLI          the binary and any fixed leading arguments, after `--`.
  --classes    comma list; when given, the error class must be one of them.
  --rust-cli04 accepted and ignored. Rust CLI-04 requires `retryable` and
               `schema_version` in an error document, so the flag softens nothing.
  --legacy-code accept `error.code` and `error.exit` where `error.kind` and the
               top-level `exit_code` are missing, for the one dual-emit release
               a tool takes to migrate. Removed in the next release of this check.
  --sentinel   a fake token the caller puts in a credential channel of a failing
               call (an environment variable, a header, a --password value); it
               must not appear in stdout or stderr. Never put it in the argument
               the error message must name (UX-AGENT-09 e): that echo is correct
               and would be reported. The CLI inherits this process's
               environment, so run `MYTOOL_TOKEN=tok-SENTINEL json_output_check.py
               --sentinel tok-SENTINEL ...`.
  --must-only  report SHOULD findings but do not fail on them.

Exit codes: 0 clean, 1 findings, 2 usage or a case that did not behave as named.
Run as: python3 -I json_output_check.py ...
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
LEAK = re.compile(r"authorization:|bearer |traceback|\.rs:[0-9]+", re.IGNORECASE)


class Usage(Exception):
    pass


def run(argv: list[str], timeout: float) -> tuple[int | None, str, str]:
    env = dict(os.environ, NO_COLOR="1")
    try:
        # S603: argv is the CLI under test, named by the caller on the command line.
        p = subprocess.run(  # noqa: S603
            argv,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout,
            env=env,
            check=False,
        )
    except subprocess.TimeoutExpired as e:
        return None, e.stdout or "", e.stderr or ""
    except OSError as e:
        raise Usage(f"cannot run {argv[0]}: {e}") from e
    return p.returncode, p.stdout, p.stderr


def one_document(text: str):
    """The single JSON document in text, or None when it is not exactly one."""
    body = text.strip()
    if not body:
        return None
    try:
        doc, end = json.JSONDecoder().raw_decode(body)
    except ValueError:
        return None
    return doc if not body[end:].strip() else None


def has_null(value) -> bool:
    if value is None:
        return True
    if isinstance(value, dict):
        return any(has_null(v) for v in value.values())
    if isinstance(value, list):
        return any(has_null(v) for v in value)
    return False


def check_error_doc(doc: dict, code: int | None, classes: set[str], legacy: bool, add) -> None:
    err = doc.get("error")
    if not isinstance(err, dict):
        add("UX-AGENT-09", "MUST", "error document has no `error` object")
        return
    slug = err.get("kind")
    if slug is None and legacy:
        slug = err.get("code")
    if not isinstance(slug, str) or not re.fullmatch(r"[a-z][a-z0-9_]*", slug):
        add("UX-AGENT-09", "MUST", "`error.kind` is missing or not a lower-case slug")
    elif classes and slug not in classes:
        add("UX-AGENT-09", "MUST", f"error class {slug!r} is not in the documented vocabulary")
    exit_field = doc.get("exit_code")
    if exit_field is None and legacy:
        exit_field = err.get("exit")
    if exit_field != code or isinstance(exit_field, bool):
        add(
            "UX-AGENT-09",
            "MUST",
            f"`exit_code` {exit_field!r} differs from process exit {code}",
        )
    if not isinstance(doc.get("command"), str):
        add("UX-AGENT-09", "MUST", "`command` is missing or not a string")
    if not isinstance(err.get("context"), dict):
        add("UX-AGENT-09", "MUST", "`error.context` is missing or not an object")
    if has_null(doc):
        add("UX-AGENT-09", "MUST", "the error document holds a `null`")
    if "retryable" not in err:
        add(
            "UX-AGENT-09",
            "MUST",
            "`retryable` is absent (send it as false too)",
        )
    elif not isinstance(err["retryable"], bool):
        add("UX-AGENT-09", "MUST", "`retryable` is not a boolean")
    if not isinstance(err.get("message"), str) or not err["message"].strip():
        add("UX-AGENT-09", "MUST", "`message` is missing or empty")
    ra = err.get("retry_after_seconds")
    if ra is not None and (isinstance(ra, bool) or not isinstance(ra, (int, float)) or ra < 0):
        add("UX-AGENT-09", "MUST", "`retry_after_seconds` is not a non-negative number")
    if '{"errors"' in str(err.get("message", "")):
        add("UX-AGENT-14", "MUST", "message echoes a raw upstream body")


@dataclass(frozen=True)
class Options:
    fmt: list[str]
    alias: str = ""
    timeout: float = 30.0
    classes: frozenset[str] = frozenset()
    cli04: bool = False
    sentinel: str = ""
    legacy: bool = False


def check(cli: list[str], cases: dict[str, str], opts: Options) -> list[tuple[str, str, str]]:
    fmt, alias, timeout = opts.fmt, opts.alias, opts.timeout
    classes, sentinel = opts.classes, opts.sentinel
    findings: list[tuple[str, str, str]] = []
    for name, spec in cases.items():
        args = shlex.split(spec)

        def add(rid: str, sev: str, msg: str, name: str = name) -> None:
            findings.append((rid, sev, f"[{name}] {msg}"))

        after = run(cli + args + fmt, timeout)
        before = run(cli + fmt + args, timeout)
        if after[0] is None or before[0] is None:
            add(
                "UX-AGENT-11",
                "MUST",
                f"no exit within {timeout:g} s: give the operation a deadline",
            )
            continue
        want_ok = name == "success"
        runs = {"after": after, "before": before}
        good = {k: r for k, r in runs.items() if (r[0] == 0) == want_ok}
        if not good:
            raise Usage(
                f"case {name!r} exited {after[0]} and {before[0]}: give a command that "
                f"{'succeeds' if want_ok else 'fails'}"
            )
        parsed = [r for k, r in good.items() if isinstance(one_document(r[1]), dict)]
        ref = parsed[0] if parsed else next(iter(good.values()))
        for label, (code, out, err) in runs.items():
            if label not in good:
                add(
                    "UX-AGENT-01",
                    "MUST",
                    f"with the flag {label} the subcommand the exit code is {code}",
                )
                continue
            doc = one_document(out)
            if not isinstance(doc, dict):
                add(
                    "UX-AGENT-03",
                    "MUST",
                    f"stdout with the flag {label} the subcommand is not exactly one JSON object",
                )
                continue
            sv = doc.get("schema_version")
            if isinstance(sv, bool) or not isinstance(sv, int):
                add("UX-AGENT-04", "MUST", f"no integer `schema_version` (flag {label})")
            if not want_ok and runs[label] is ref:
                check_error_doc(doc, code, classes, opts.legacy, add)
            blob = out + err
            if sentinel and sentinel in blob:
                add("UX-AGENT-14", "MUST", "the sentinel text reaches stdout or stderr")
            if not want_ok and LEAK.search(blob):
                add(
                    "UX-AGENT-14",
                    "MUST",
                    "output carries an authorization value, a trace or a source location",
                )
        if (after[0], after[1]) != (before[0], before[1]):
            add("UX-AGENT-01", "MUST", "exit code or stdout changes with the flag position")
        if want_ok and alias:
            alt = run(cli + args + [alias], timeout)
            if (alt[0], alt[1]) != (ref[0], ref[1]):
                add("UX-AGENT-02", "SHOULD", f"{alias} does not behave as {' '.join(fmt)}")
    return findings


def main(argv: list[str]) -> int:
    if argv == ["--self-test"]:
        return self_test()
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0], add_help=True)
    p.add_argument("--success")
    p.add_argument("--not-found", dest="not_found")
    p.add_argument("--usage")
    p.add_argument("--format-flag", default="--format json")
    p.add_argument("--alias-flag", default="--json")
    p.add_argument("--timeout", type=float, default=30.0)
    p.add_argument("--classes", default="")
    p.add_argument("--rust-cli04", action="store_true")
    p.add_argument("--legacy-code", dest="legacy_code", action="store_true")
    p.add_argument("--sentinel", default="")
    p.add_argument("--must-only", action="store_true")
    p.add_argument("cli", nargs="*", help="the binary, after --")
    a = p.parse_args(argv)
    cases = {
        k: v
        for k, v in (("success", a.success), ("not_found", a.not_found), ("usage", a.usage))
        if v
    }
    if not a.cli or not cases:
        p.error("give the CLI after `--` and at least one of --success, --not-found, --usage")
    try:
        findings = check(
            a.cli,
            cases,
            Options(
                shlex.split(a.format_flag),
                a.alias_flag,
                a.timeout,
                frozenset(c for c in a.classes.split(",") if c),
                a.rust_cli04,
                a.sentinel,
                a.legacy_code,
            ),
        )
    except Usage as e:
        print(f"usage: {e}", file=sys.stderr)
        return 2
    for rid, sev, msg in findings:
        print(f"{rid} {sev}: {msg}")
    failing = [f for f in findings if f[1] == "MUST" or not a.must_only]
    return 1 if failing else 0


def self_test() -> int:
    def expect(cond: bool, what: str) -> None:
        if not cond:
            raise SystemExit(f"self-test: {what}")

    py = sys.executable
    cases = {"success": "about", "not_found": "describe nope/x", "usage": "about --bogus"}
    fmt = ["--format", "json"]
    good = check([py, str(HERE / "fixtures/json/pass_cli.py")], cases, Options(fmt, "--json", 20))
    expect(not good, f"clean fixture reported {good}")
    unresolved = check(
        [py, str(HERE / "fixtures/json/pass_cli.py")],
        {"usage": "--bogus"},
        Options(fmt, "--json", 20),
    )
    expect(not unresolved, f'usage error with "command": "" reported {unresolved}')
    bad = check(
        [py, str(HERE / "fixtures/json/fail_cli.py")],
        cases,
        Options(fmt, "--json", 20, sentinel="tok-X"),
    )
    ids = {f[0] for f in bad}
    for want in (
        "UX-AGENT-01",
        "UX-AGENT-02",
        "UX-AGENT-03",
        "UX-AGENT-04",
        "UX-AGENT-09",
        "UX-AGENT-14",
    ):
        expect(want in ids, f"planted violation {want} not found in {sorted(ids)}")
    leaky = check(
        [py, str(HERE / "fixtures/json/pass_cli.py")],
        {"not_found": "describe tok-X"},
        Options(fmt, "", 20, sentinel="tok-X"),
    )
    expect(
        any(f[0] == "UX-AGENT-14" for f in leaky),
        "sentinel in the named input must be reported",
    )
    os.environ["MYTOOL_TOKEN"] = "tok-X"  # noqa: S105 - fake sentinel
    credential = check(
        [py, str(HERE / "fixtures/json/pass_cli.py")],
        {"not_found": "describe nope/x"},
        Options(fmt, "", 20, sentinel="tok-X"),
    )
    expect(not credential, f"sentinel in env only was reported: {credential}")
    soft = check(
        [py, str(HERE / "fixtures/json/fail_cli.py")],
        {"not_found": "describe nope/x"},
        Options(fmt, "", 20, cli04=True),
    )
    expect(
        any(f[0] == "UX-AGENT-04" and f[1] == "MUST" for f in soft)
        and not any(f[1] == "SHOULD" and f[0] in ("UX-AGENT-04", "UX-AGENT-09") for f in soft),
        "rust-cli04 must not soften 04 or 09",
    )
    os.environ["FIXTURE_LEGACY"] = "1"
    old = check(
        [py, str(HERE / "fixtures/json/pass_cli.py")],
        {"not_found": "describe nope/x"},
        Options(fmt, "", 20),
    )
    kept = check(
        [py, str(HERE / "fixtures/json/pass_cli.py")],
        {"not_found": "describe nope/x"},
        Options(fmt, "", 20, legacy=True),
    )
    del os.environ["FIXTURE_LEGACY"]
    expect(
        any("`error.kind`" in f[2] for f in old) and any("`exit_code`" in f[2] for f in old),
        f"legacy spelling must fail without --legacy-code: {old}",
    )
    expect(
        not any("`error.kind`" in f[2] or "`exit_code`" in f[2] for f in kept),
        f"--legacy-code must accept code and exit: {kept}",
    )
    expect(
        has_null({"a": [1, {"b": None}]}) and not has_null({"a": [1, {"b": 0}]}),
        "has_null",
    )
    expect(
        one_document('{"a":1}\n') == {"a": 1} and one_document('{"a":1}\n{"b":2}') is None,
        "one_document",
    )
    try:
        check(
            [py, str(HERE / "fixtures/json/pass_cli.py")],
            {"success": "describe nope"},
            Options(fmt, "", 20),
        )
        expect(False, "a failing success case must raise Usage")
    except Usage:
        pass
    print("json_output_check self-test: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
