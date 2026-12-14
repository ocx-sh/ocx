#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Lint emitted JSON documents and JSON Lines streams for bytes, values, presence and envelopes.

  json_sample_lint.py [--tool NAME] [--vocabulary PATH] [--exemptions PATH] [--today YYYY-MM-DD]
                      [--format plain|json] [--json] [--must-only] SAMPLE...
  json_sample_lint.py --cases PATH [--surface DUMP] [--timeout DURATION] [options] -- BIN [ARG...]
  json_sample_lint.py --self-test

A SAMPLE is a .json file (one document) or a .jsonl file (a stream). With --cases, the binary
after -- runs once per case of cases.toml and its stdout and exit code are linted.

Decides (V = vocabulary.toml needed, C = cases mode needed):
  JDOC-SHAPE-01 one object per document; JDOC-EVO-01 schema_version first
  JDOC-SHAPE-06 no null under omit (V); JDOC-SHAPE-08 items and warnings are arrays
  JDOC-SHAPE-12 empty case (C); JDOC-SHAPE-17 bytes; JDOC-SHAPE-18 sorted keys (V)
  JDOC-SHAPE-22 stream framing; JDOC-SHAPE-23 and 24 findings documents
  JDOC-SHAPE-25, 26, 27 error envelope; JDOC-SHAPE-29 exit versus document (C)
  JDOC-SHAPE-30 usage case (C, V); JDOC-NAME-12 timestamps; JDOC-NAME-15 _ms keys
  JDOC-NAME-17 safe integers; JDOC-NAME-20 non-finite; JDOC-NAME-21 floats (V)
  JDOC-NAME-22 digests; JDOC-NAME-25 portable paths (V); JDOC-NAME-27 duplicate keys, -0
  JDOC-NAME-31 one type per key path; JDOC-EVO-29 requires
  FAM-VOC-03 forbidden keys (V); FAM-VOC-15 digest-shaped values; FAM-VOC-16 kind values (V)
  FAM-GATE-08 cases per JSON-emitting leaf: success, usage, and not_found or empty (C, --surface)

Does not decide: key case and enum case (schema only, FAM-GATE-10), required versus optional,
enum membership, the meaning of null, cross-field rules, determinism across reruns
(JDOC-SHAPE-19), machine-local paths (JDOC-SHAPE-20), JDOC-SHAPE-06 under the null policy
(needs a schema), JDOC-SHAPE-17 on a pty (B probe), JDOC-SHAPE-22 on a killed stream.
Findings of the shipped halves: the schema_version value and position of a findings document
belong to JDOC-EVO-01 and JDOC-SHAPE-23, a missing retryable to JDOC-SHAPE-27, and a stream
line 1 without schema_version to JDOC-EVO-01. An array item takes the key of its array with one
trailing s removed for JDOC-NAME-22 and FAM-VOC-15.

Fails on MUST and SHOULD findings; --must-only fails on MUST only.
Exit 0 clean, 1 findings, 2 usage error or broken input.
"""

from __future__ import annotations

import fnmatch
import os
import pathlib
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # noqa: PTH100, PTH120 - python3 -I drops the script directory
sys.dont_write_bytecode = True

from _common import (  # noqa: E402
    EXIT_CLEAN,
    EXIT_FINDINGS,
    EXIT_USAGE,
    MAX_SAFE_INT,
    Exemptions,
    JFloat,
    JInt,
    Parser,
    Report,
    StrictJSONError,
    Usage,
    _check_table,
    add_common,
    display_path,
    family_tool,
    fidelity_line,
    load_surface,
    load_vocabulary,
    materialize_fixtures,
    output_format,
    read_toml,
    run,
    strict_loads,
    write_stdout,
)

DECIDES = (
    "FAM-GATE-08",
    "FAM-VOC-03",
    "FAM-VOC-15",
    "FAM-VOC-16",
    "JDOC-EVO-01",
    "JDOC-EVO-29",
    "JDOC-NAME-12",
    "JDOC-NAME-15",
    "JDOC-NAME-17",
    "JDOC-NAME-20",
    "JDOC-NAME-21",
    "JDOC-NAME-22",
    "JDOC-NAME-25",
    "JDOC-NAME-27",
    "JDOC-NAME-31",
    "JDOC-SHAPE-01",
    "JDOC-SHAPE-06",
    "JDOC-SHAPE-08",
    "JDOC-SHAPE-12",
    "JDOC-SHAPE-17",
    "JDOC-SHAPE-18",
    "JDOC-SHAPE-22",
    "JDOC-SHAPE-23",
    "JDOC-SHAPE-24",
    "JDOC-SHAPE-25",
    "JDOC-SHAPE-26",
    "JDOC-SHAPE-27",
    "JDOC-SHAPE-29",
    "JDOC-SHAPE-30",
)
SHOULD = frozenset(
    {
        "FAM-GATE-08",
        "FAM-VOC-15",
        "FAM-VOC-16",
        "JDOC-EVO-29",
        "JDOC-NAME-21",
        "JDOC-NAME-25",
        "JDOC-SHAPE-08",
        "JDOC-SHAPE-17",
        "JDOC-SHAPE-18",
        "JDOC-SHAPE-24",
        "JDOC-SHAPE-26",
        "JDOC-SHAPE-27",
        "JDOC-SHAPE-30",
    }
)
SNAKE_RE = re.compile(r"^[a-z][a-z0-9]*(_[a-z][a-z0-9]*)*$")
TS_START = re.compile(r"^\d{4}-\d{2}-\d{2}[T ]\d{2}:")
TS_FULL = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{3}|\.\d{6}|\.\d{9})?Z$")
DIGEST_RE = re.compile(r"^(sha256:[0-9a-f]{64}|sha384:[0-9a-f]{96}|sha512:[0-9a-f]{128})$")
DIGEST_KEY = re.compile(r"(^|_)digest$")
ESCAPE_RE = re.compile(r"\\(u[0-9a-fA-F]{4}|.)")
CASE_TYPES = ("success", "empty", "not_found", "usage")
JSON_MODES = ("report", "report_then_fail", "stream")
CLASSIC_ENV = ("PATH", "SYSTEMROOT")

# Used only by --self-test fixtures that run a binary; the shared contract fixes this text.
STUB_CLI = r"""
import json, pathlib, sys
root = pathlib.Path(sys.argv[1])
for row in json.loads((root / "stub.json").read_text(encoding="utf-8")):
    if row["argv"] == sys.argv[2:]:
        out = (root / row["stdout_file"]).read_bytes() if "stdout_file" in row else b""
        sys.stdout.buffer.write(out)
        sys.stderr.write(row.get("stderr", ""))
        sys.exit(row.get("exit_code", 0))
sys.stderr.write(f"stub: no row for {sys.argv[2:]!r}\n")
sys.exit(127)
"""


def child_env(home: str) -> dict[str, str]:
    """The environment of every run: nothing but PATH, SYSTEMROOT and fixed terminal settings."""
    env = {k: os.environ[k] for k in CLASSIC_ENV if k in os.environ}
    env.update(HOME=home, USERPROFILE=home, NO_COLOR="1", TERM="dumb", PAGER="cat", COLUMNS="200")
    return env


def ptr_join(parent: str, key: object) -> str:
    return f"{parent}/{str(key).replace('~', '~0').replace('/', '~1')}"


def ptr_match(pattern: str, pointer: str) -> bool:
    """RFC 6901 pointer match in which a segment * matches any one segment."""
    want, got = pattern.split("/"), pointer.split("/")
    return len(want) == len(got) and all(w in ("*", g) for w, g in zip(want, got, strict=True))


def kind_of(node: object) -> str:
    if node is None:
        return "null"
    for kind, test in (
        ("boolean", lambda n: isinstance(n, bool)),
        ("object", lambda n: isinstance(n, dict)),
        ("array", lambda n: isinstance(n, list)),
        ("string", lambda n: isinstance(n, str)),
        ("integer", lambda n: isinstance(n, int)),
    ):
        if test(node):
            return kind
    return "fractional number"


def first_null(node: object, pointer: str = "") -> str | None:
    if node is None:
        return pointer or "/"
    items = (
        node.items()
        if isinstance(node, dict)
        else enumerate(node)
        if isinstance(node, list)
        else ()
    )
    for key, value in items:
        found = first_null(value, ptr_join(pointer, key))
        if found:
            return found
    return None


def parse_duration(text: str) -> float:
    match = re.fullmatch(r"(\d+)(ms|s|m)", text)
    if not match:
        raise Usage(f"--timeout {text!r}: expected <n>ms, <n>s or <n>m")
    return int(match[1]) * {"ms": 0.001, "s": 1, "m": 60}[match[2]]


class Lint:
    """The sample rules, one linter per run; findings go to the shared Report."""

    def __init__(self, report: Report, vocab: dict | None, tool: str | None) -> None:
        self.r = report
        self.vocab = vocab
        self.tool = tool
        row = family_tool(vocab, tool) if tool else {}
        self.foreign = row is None
        row = row or {}
        v = vocab or {}
        j = v.get("json", {})
        presence = j.get("presence", {})
        self.sorted = (row.get("key_order") or v.get("key_order") or "declaration") == "sorted"
        self.policy = row.get("presence") or presence.get("policy")
        self.opaque = presence.get("opaque_paths", [])
        self.digits = j.get("timestamp_digits")
        self.floats = j.get("float_paths", [])
        self.portable = j.get("portable_paths", [])
        self.maps = j.get("map_paths", [])
        self.mirrors = j.get("mirrors", [])
        self.forbidden = [re.compile(p) for t in v.get("term", []) for p in t.get("forbidden", [])]
        self.kinds = v.get("kind", {}).get("values", [])
        self.error_kinds = v.get("error_kinds", {})
        self.usage_class = v.get("exit", {}).get("usage", {}).get("class", [])
        self.report_then_fail = row.get("report_then_fail", [])
        self.stars: dict[
            tuple[str, str], str
        ] = {}  # (file, pointer) -> pointer with array indices as *
        self.skip_ran: set[str] = set()  # rules that ran in part: never listed under ran
        self.types: dict[str, dict[str, tuple[str, str]]] = {}
        self.kind_exit: dict[str, dict[object, str]] = {}

    def declare(self, cases: bool, surface: bool) -> None:
        """Mark each rule as ran, or as did not run with the input it lacks."""
        blocked = {}
        if not self.vocab:
            for rule in ("JDOC-SHAPE-06", "JDOC-SHAPE-18", "JDOC-NAME-21"):
                blocked[rule] = "registry"
        if self.policy == "null":
            blocked["JDOC-SHAPE-06"] = "schema"
        elif not self.policy:
            blocked["JDOC-SHAPE-06"] = "registry"
        for rule, have in (
            ("JDOC-NAME-25", self.portable),
            ("FAM-VOC-03", self.forbidden),
            ("FAM-VOC-16", self.kinds),
        ):
            if not have:
                blocked[rule] = "registry"
        if cases:
            if not self.usage_class:
                blocked["JDOC-SHAPE-30"] = "registry"
            if not surface:
                blocked["FAM-GATE-08"] = "surface"
        else:
            for rule in ("JDOC-SHAPE-12", "JDOC-SHAPE-30", "FAM-GATE-08"):
                blocked[rule] = "cases"
            blocked["JDOC-SHAPE-29"] = "exit code"
        for rule in DECIDES:
            if rule in blocked:
                self.r.missing(rule, blocked[rule])
            else:
                self.r.checked(rule)

    def hit(  # noqa: PLR0913 - one keyword per optional record field
        self,
        path: str,
        rule: str,
        message: str,
        *,
        line: int | None = None,
        pointer: str | None = None,
        severity: str | None = None,
        command: str | None = None,
        tool: str | None = None,
    ) -> None:
        if rule not in self.r.ran:
            return  # the rule's input is missing (declare put it in did not run)
        if self.foreign:
            self.r.note("info", f"{self.tool} (foreign tool): {message}", rule=rule, path=path)
            return
        sev = severity or ("should" if rule in SHOULD else "must")
        self.r.finding(
            path,
            rule,
            sev,
            message,
            line=line,
            tool=tool or self.tool,
            command=command,
            pointer=pointer,
        )

    # ---- bytes ----------------------------------------------------------------------------

    def byte_checks(self, path: str, data: bytes, stream: bool) -> None:
        bad = "JDOC-SHAPE-17"
        if not data:
            return
        if data.startswith(b"\xef\xbb\xbf"):
            self.hit(path, bad, "byte order mark; write UTF-8 without BOM")
        if b"\r" in data:
            line = data[: data.index(b"\r")].count(b"\n") + 1
            self.hit(path, bad, "carriage return; end lines with \\n only", line=line)
        text = data.decode("utf-8", "replace")
        for m in ESCAPE_RE.finditer(text):
            if m[1][0] == "u" and int(m[1][1:], 16) >= 0x20:
                line = text.count("\n", 0, m.start()) + 1
                self.hit(
                    path,
                    bad,
                    f"escape \\{m[1]} of a printable character; write it literally",
                    line=line,
                )
                break
        if stream:
            return
        if not data.endswith(b"\n"):
            self.hit(path, bad, "no final newline; end the document with exactly one \\n")
        elif data.endswith(b"\n\n"):
            self.hit(path, bad, "more than one final newline; end with exactly one \\n")
        lines = data.split(b"\n")
        if len(data) <= 65536 and len(lines) > 2:
            second = lines[1]
            if not second.startswith(b"  ") or second.startswith(b"   "):
                self.hit(path, bad, "line 2 does not start with exactly two spaces", line=2)

    # ---- parse ----------------------------------------------------------------------------

    def parse(
        self, path: str, data: bytes, syntax_rule: str, line: int | None = None
    ) -> tuple[object, bool]:
        try:
            return strict_loads(data), True
        except StrictJSONError as err:
            if err.code == "bom":
                return self.parse(path, data[3:], syntax_rule, line)  # byte_checks reported it
            rule = {
                "duplicate_key": "JDOC-NAME-27",
                "non_finite": "JDOC-NAME-20",
                "encoding": "JDOC-SHAPE-17",
                "surrogate": "JDOC-SHAPE-17",
            }.get(err.code, syntax_rule)
            self.hit(path, rule, f"{err.code}: {err}", line=line)
            return None, False

    # ---- one document -----------------------------------------------------------------------

    def lint_document(
        self, path: str, data: bytes, *, exit_code: int | None = None, failing: bool = False
    ) -> object:
        """Lint one emitted document; return the parsed value, or None when it did not parse."""
        syntax_rule = "JDOC-SHAPE-29" if failing else "JDOC-SHAPE-01"
        self.byte_checks(path, data, stream=False)
        if not data.strip():
            self.hit(path, syntax_rule, "empty output; expected one JSON document")
            return None
        doc, ok = self.parse(path, data, syntax_rule)
        if not ok:
            return None
        if not isinstance(doc, dict):
            self.hit(path, "JDOC-SHAPE-01", f"root is {kind_of(doc)}; expected an object")
            return doc
        self.walk(path, doc, "", "", None, False, None)
        self.root_checks(path, doc, exit_code, check_version=True)
        return doc

    def walk(  # noqa: PLR0913, PLR0917 - the walk carries its position
        self,
        path: str,
        node: object,
        ptr: str,
        star: str,
        key: str | None,
        in_array: bool,
        line: int | None,
    ) -> None:
        def hit(rule: str, message: str, **kw: object) -> None:
            self.hit(path, rule, message, line=line, pointer=ptr, **kw)

        self.stars[(path, ptr)] = star
        if not (node is None and self.policy == "null"):  # null is the declared absent value there
            self.types.setdefault(star, {}).setdefault(kind_of(node), (path, ptr))
        if isinstance(node, dict):
            if self.sorted and list(node) != sorted(node):
                hit("JDOC-SHAPE-18", "keys are not in code-point order")
            in_map = any(ptr_match(p, ptr) for p in self.maps)
            for k, v in node.items():
                child = ptr_join(ptr, k)
                if not in_map and any(rx.search(k) for rx in self.forbidden):
                    self.hit(
                        path,
                        "FAM-VOC-03",
                        f"key {k!r} is a forbidden spelling",
                        line=line,
                        pointer=child,
                    )
                self.member_checks(path, k, v, child, line)
                self.walk(path, v, child, f"{star}/{k}", k, False, line)
        elif isinstance(node, list):
            for i, v in enumerate(node):
                self.walk(path, v, f"{ptr}/{i}", f"{star}/*", key, True, line)
        elif isinstance(node, str):
            self.string_checks(path, node, ptr, key, in_array, line)
        elif node is None:
            if self.policy == "omit" and not any(ptr_match(p, ptr) for p in self.opaque):
                hit("JDOC-SHAPE-06", "null under the omit policy; omit the key")
        elif isinstance(node, JInt):
            if abs(node) > MAX_SAFE_INT:
                hit("JDOC-NAME-17", f"integer {node} exceeds 2^53-1; write it as a string")
            if node == 0 and node.token.startswith("-0"):
                hit("JDOC-NAME-27", "negative zero -0; write 0", severity="should")
        elif isinstance(node, JFloat):
            if self.vocab and not any(ptr_match(p, ptr) for p in self.floats):
                hit("JDOC-NAME-21", f"fractional number {node.token}; use an integer in a unit")
            if node == 0 and node.token.startswith("-0"):
                hit("JDOC-NAME-27", f"negative zero {node.token}; write 0", severity="should")

    def member_checks(self, path: str, k: str, v: object, ptr: str, line: int | None) -> None:
        def hit(rule: str, message: str) -> None:
            self.hit(path, rule, message, line=line, pointer=ptr)

        if k.endswith(("_ms", "_seconds", "_days")) and not (isinstance(v, JInt) and v >= 0):
            hit("JDOC-NAME-15", f"{k} is not a non-negative integer")
        if k in ("items", "warnings") and not isinstance(v, list):
            hit("JDOC-SHAPE-08", f"{k} is {kind_of(v)}; expected an array")
        if k == "requires" and isinstance(v, list):
            if not v:
                hit("JDOC-EVO-29", "requires is an empty array; omit the member")
            elif not all(isinstance(s, str) and SNAKE_RE.match(s) for s in v):
                hit("JDOC-EVO-29", "requires holds a value that is not lowercase snake case")
        if (
            k == "kind"
            and isinstance(v, str)
            and ptr != "/error/kind"
            and self.kinds
            and v not in self.kinds
        ):
            hit("FAM-VOC-16", f"kind {v!r} is not in [kind].values")

    def string_checks(  # noqa: PLR0913, PLR0917 - one value and its position
        self, path: str, v: str, ptr: str, key: str | None, in_array: bool, line: int | None
    ) -> None:
        def hit(rule: str, message: str) -> None:
            self.hit(path, rule, message, line=line, pointer=ptr)

        if TS_START.match(v):
            full = TS_FULL.match(v)
            if not full:
                hit("JDOC-NAME-12", f"timestamp {v!r} is not RFC 3339 UTC with T and Z")
            elif self.digits is not None and len(full[1] or ".") - 1 != self.digits:
                hit(
                    "JDOC-NAME-12",
                    f"timestamp {v!r} has {len(full[1] or '.') - 1} fraction digits, expected {self.digits}",
                )
        if key is not None:
            name = key.removesuffix("s") if in_array else key
            is_digest = bool(DIGEST_KEY.search(name))
            if is_digest and not DIGEST_RE.match(v):
                hit(
                    "JDOC-NAME-22",
                    f"{key} value is not sha256:, sha384: or sha512: plus lowercase hex",
                )
            elif not is_digest and DIGEST_RE.match(v):
                hit(
                    "FAM-VOC-15",
                    f"a digest value sits under {key!r}; name the key digest or *_digest",
                )
        if any(ptr_match(p, ptr) for p in self.portable) and (
            v.startswith("/") or re.match(r"^[A-Za-z]:", v) or "\\" in v or ".." in v.split("/")
        ):
            hit("JDOC-NAME-25", f"path {v!r} is not portable; use a relative path with /")

    # ---- document roots -----------------------------------------------------------------------

    def root_checks(
        self,
        path: str,
        doc: dict,
        exit_code: int | None,
        *,
        check_version: bool,
        line: int | None = None,
    ) -> None:
        def hit(rule: str, message: str, ptr: str = "", **kw: object) -> None:
            self.hit(path, rule, message, line=line, pointer=ptr, **kw)

        version = doc.get("schema_version")
        if check_version:
            if not (isinstance(version, JInt) and version >= 1):
                hit("JDOC-EVO-01", "schema_version is missing or not an integer of 1 or more")
            elif not self.sorted and "findings" not in doc and next(iter(doc)) != "schema_version":
                hit("JDOC-EVO-01", "schema_version is not the first key", severity="should")
        if "findings" in doc:
            self.findings_doc(path, doc, line)
        if "error" in doc:
            self.error_doc(path, doc, exit_code, line)

    def findings_doc(self, path: str, doc: dict, line: int | None) -> None:
        def hit(message: str, ptr: str) -> None:
            self.hit(path, "JDOC-SHAPE-23", message, line=line, pointer=ptr)

        if next(iter(doc)) != "schema_version":
            hit("schema_version is not the first key", "")
        findings = doc["findings"]
        if not isinstance(findings, list):
            hit("findings is not an array", "/findings")
            return
        for i, f in enumerate(findings):
            at = f"/findings/{i}"
            if not isinstance(f, dict):
                hit("finding is not an object", at)
                continue
            for name in ("path", "rule", "severity", "message"):
                if not isinstance(f.get(name), str):
                    hit(f"finding lacks string {name}", at)
            if f.get("severity") not in (None, "must", "should") and isinstance(
                f.get("severity"), str
            ):
                hit(f"severity {f['severity']!r} is not must or should", at)
            for name in ("line", "column"):
                if name in f and not (isinstance(f[name], JInt) and f[name] >= 1):
                    hit(f"{name} is not an integer of 1 or more", at)
            for name in ("page", "file", "where", "location"):
                if name in f:
                    hit(f"finding key {name!r}; use path", at)
            fpath = f.get("path")
            if isinstance(fpath, str) and ("\\" in fpath or fpath.startswith("./")):
                hit(f"path {fpath!r} has a backslash or a leading ./", at)
            msg = f.get("message")
            if isinstance(msg, str) and ("\n" in msg or "\x1b" in msg):
                hit("message has a newline or an escape character", at)
        skipped = doc.get("skipped", [])
        for i, s in enumerate(skipped if isinstance(skipped, list) else []):
            if not (
                isinstance(s, dict)
                and isinstance(s.get("path"), str)
                and isinstance(s.get("reason"), str)
            ):
                hit("skipped item lacks string path or reason", f"/skipped/{i}")
        keys = []
        for f in findings:
            if not isinstance(f, dict) or not all(
                isinstance(f.get(n), str) for n in ("path", "rule", "message")
            ):
                return
            line_no = f.get("line", 0)
            keys.append(
                (f["path"], line_no if isinstance(line_no, int) else 0, f["rule"], f["message"])
            )
        if keys != sorted(keys):
            self.hit(
                path,
                "JDOC-SHAPE-24",
                "findings are not sorted by (path, line, rule, message)",
                line=line,
                pointer="/findings",
            )

    def error_doc(self, path: str, doc: dict, exit_code: int | None, line: int | None) -> None:
        def hit(rule: str, message: str, ptr: str = "/error") -> None:
            self.hit(path, rule, message, line=line, pointer=ptr)

        if not isinstance(doc.get("command"), str):
            hit("JDOC-SHAPE-25", "document lacks string command", "")
        code = doc.get("exit_code")
        if not isinstance(code, JInt):
            hit("JDOC-SHAPE-25", "document lacks integer exit_code", "")
        elif exit_code is not None and code != exit_code:
            hit("JDOC-SHAPE-25", f"exit_code {code} differs from process exit {exit_code}", "")
        err = doc["error"]
        if not isinstance(err, dict):
            hit("JDOC-SHAPE-25", "error is not an object")
            return
        for name in ("kind", "message"):
            if not isinstance(err.get(name), str):
                hit("JDOC-SHAPE-25", f"error lacks string {name}")
        if not isinstance(err.get("context"), dict):
            hit("JDOC-SHAPE-25", "error lacks object context")
        if "retryable" not in err:
            hit("JDOC-SHAPE-27", "error lacks retryable")
        elif not isinstance(err["retryable"], bool):
            hit("JDOC-SHAPE-25", "error.retryable is not a boolean")
        for name in ("exit", "code"):
            if name in err:
                hit("JDOC-SHAPE-25", f"error has {name!r}; the exit code lives in exit_code")
        null_at = first_null(doc)
        if null_at:
            hit("JDOC-SHAPE-25", "null in an error document; omit the member", null_at)
        kind = err.get("kind")
        if isinstance(kind, str):
            if not SNAKE_RE.match(kind):
                hit("JDOC-SHAPE-26", f"error.kind {kind!r} is not snake case", "/error/kind")
            elif self.error_kinds and kind not in self.error_kinds:
                hit("JDOC-SHAPE-26", f"error.kind {kind!r} is not in [error_kinds]", "/error/kind")
            if exit_code is not None:
                group = "usage" if exit_code in self.usage_class else exit_code
                seen = self.kind_exit.setdefault(kind, {})
                seen.setdefault(group, path)
        detail = err.get("detail")
        if isinstance(detail, str) and not SNAKE_RE.match(detail):
            hit("JDOC-SHAPE-26", f"error.detail {detail!r} is not snake case", "/error/detail")

    # ---- streams ------------------------------------------------------------------------------

    def lint_stream(self, path: str, data: bytes) -> None:
        rule = "JDOC-SHAPE-22"
        self.byte_checks(path, data, stream=True)
        if not data.strip():
            self.hit(path, "JDOC-SHAPE-01", "empty output; expected a JSON Lines stream")
            return
        if not data.endswith(b"\n"):
            self.hit(path, rule, "no final newline")
        raw = data.split(b"\n")
        if raw[-1] == b"":
            raw.pop()
        records: list[tuple[int, dict]] = []
        for number, row in enumerate(raw, 1):
            if not row.strip():
                self.hit(path, rule, "blank line", line=number)
                continue
            rec, ok = self.parse(path, row, rule, number)
            if not ok:
                continue
            if not isinstance(rec, dict):
                self.hit(path, rule, f"record is {kind_of(rec)}; expected an object", line=number)
                continue
            kind = rec.get("type")
            if not isinstance(kind, str):
                self.hit(path, rule, "record lacks string type", line=number)
                kind = ""
            self.walk(path, rec, "", f"{kind}:", None, False, number)
            if number == 1:
                self.root_checks(path, rec, None, check_version=True, line=1)
            records.append((number, rec))
        if not records or records[0][0] != 1 or records[0][1].get("type") != "start":
            self.hit(path, rule, "line 1 is not a record with type start", line=1)
        ends = [(n, r) for n, r in records if r.get("type") == "end"]
        if len(ends) != 1:
            self.hit(path, rule, f"{len(ends)} end records; expected exactly one")
        elif ends[0][0] != records[-1][0]:
            self.hit(path, rule, "end record is not the last line", line=ends[0][0])
        elif not isinstance(ends[0][1].get("ok"), bool):
            self.hit(path, rule, "end record lacks boolean ok", line=ends[0][0])

    # ---- run level ------------------------------------------------------------------------------

    def fold(self) -> None:
        """One finding per file, rule and pointer with array indices replaced by * (S14)."""
        groups: dict[tuple, list[dict]] = {}
        kept: list[dict] = []
        for f in self.r.findings:
            star = self.stars.get((f["path"], f.get("pointer", "")))
            if star and "*" in star and ":" not in star.split("/", 1)[0]:
                groups.setdefault((f["path"], f["rule"], star), []).append(f)
            else:
                kept.append(f)
        for (_, _, star), hits in groups.items():
            first = dict(hits[0], pointer=star)
            if len(hits) > 1:
                first["message"] += f" ({len(hits)} places)"
            kept.append(first)
        self.r.findings = kept

    def finish(self) -> None:
        for star, kinds in sorted(self.types.items()):
            if len(kinds) > 1:
                path, ptr = list(kinds.values())[1]
                self.hit(
                    path,
                    "JDOC-NAME-31",
                    f"key path {star or '/'} has types {', '.join(kinds)}",
                    pointer=ptr,
                )
        for kind, groups in sorted(self.kind_exit.items()):
            if len(groups) > 1:
                path = list(groups.values())[1]
                self.hit(
                    path,
                    "JDOC-SHAPE-26",
                    f"error.kind {kind!r} maps to exit codes {', '.join(map(str, groups))}",
                )


def load_cases(path: pathlib.Path) -> dict:
    raw = read_toml(path)
    where = display_path(path)
    _check_table(where, raw, {"schema_version", "case"}, {"tool", "timeout"})
    if raw["schema_version"] != 1:
        raise Usage(f"{where}: schema_version must be 1", "invalid_input")
    for i, case in enumerate(raw["case"]):
        _check_table(f"{where}: case[{i}]", case, {"command", "type", "argv"}, {"cwd", "timeout"})
        if case["type"] not in CASE_TYPES:
            raise Usage(
                f"{where}: case[{i}].type {case['type']!r} is not one of {CASE_TYPES}",
                "invalid_input",
            )
    return raw


def run_case(
    binary: list[str], case: dict, base: pathlib.Path, timeout: float
) -> tuple[bytes, int]:
    with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as empty:
        cwd = base / case["cwd"] if "cwd" in case else pathlib.Path(empty)
        try:
            done = subprocess.run(  # noqa: S603 - argv is a list, never a shell string
                [*binary, *case["argv"]],
                cwd=cwd,
                env=child_env(home),
                stdin=subprocess.DEVNULL,
                capture_output=True,
                timeout=timeout,
                check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as err:
            raise Usage(f"case {case['command']} {case['type']}: {err}", "invalid_input") from None
    return done.stdout, done.returncode


def surface_nodes(dump: dict) -> list[dict]:
    nodes, stack = [], [dump["root"]]
    while stack:
        node = stack.pop()
        nodes.append(node)
        stack.extend(node.get("commands", []))
    return nodes


def required_cases(node: dict, knows_required: bool) -> list[str]:
    """success and usage always; not_found for a leaf with a required operand, else empty."""
    operands = [a for a in node.get("args", []) if not (a.get("long") or a.get("short"))]
    operands = [a for a in operands if not a.get("passthrough")]
    named = any(a.get("required") or not knows_required for a in operands)
    return ["success", "usage", "not_found" if named else "empty"]


def lint_cases(
    lint: Lint,
    cases_path: pathlib.Path,
    binary: list[str],
    default_timeout: float,
    dump_path: pathlib.Path | None,
) -> None:
    spec = load_cases(cases_path)
    base = cases_path.parent
    timeout = parse_duration(spec["timeout"]) if "timeout" in spec else default_timeout
    seen: dict[str, set[str]] = {}
    for case in spec["case"]:
        out, code = run_case(
            binary, case, base, parse_duration(case["timeout"]) if "timeout" in case else timeout
        )
        label = f"{display_path(cases_path)}::{case['command']}::{case['type']}"
        seen.setdefault(case["command"], set()).add(case["type"])
        doc = lint.lint_document(label, out, exit_code=code, failing=code != 0)
        root = doc if isinstance(doc, dict) else None
        if (
            code != 0
            and root is not None
            and "error" not in root
            and case["command"] not in lint.report_then_fail
        ):
            lint.hit(label, "JDOC-SHAPE-29", f"exit {code} without an error document")
        if code == 0 and root is not None and "error" in root:
            lint.hit(label, "JDOC-SHAPE-29", "exit 0 with an error document")
        if case["type"] == "not_found" and code == 0:
            lint.hit(
                label,
                "JDOC-SHAPE-12",
                "not_found case exited 0; a missing exact name exits non-zero with a not_found "
                "error document",
            )
        if case["type"] == "empty" and not (
            code == 0 and root is not None and root.get("items") == []
        ):
            lint.hit(
                label,
                "JDOC-SHAPE-12",
                f"empty case: expected exit 0 and items == [], got exit {code}",
            )
        if case["type"] == "usage":
            error = root.get("error") if root else None
            if code not in lint.usage_class:
                lint.hit(
                    label,
                    "JDOC-SHAPE-30",
                    f"usage case exits {code}; expected one of {lint.usage_class}",
                )
            elif not (isinstance(error, dict) and error.get("kind") == "usage_error"):
                lint.hit(
                    label, "JDOC-SHAPE-30", "usage case document has no error.kind usage_error"
                )
    if dump_path is None:
        return
    dump = load_surface(dump_path)
    nodes = surface_nodes(dump)
    known = {" ".join(n["path"]) for n in nodes}
    has_mode = "output_mode" in dump["extractor"]["recovered_fields"] or any(
        "output_mode" in n for n in nodes
    )
    knows = "required" in dump["extractor"]["recovered_fields"]
    unknown: list[str] = []
    for node in nodes:
        name = " ".join(node["path"])
        if node.get("commands") or (has_mode and node.get("output_mode") not in JSON_MODES):
            continue
        lacking = [t for t in required_cases(node, knows) if t not in seen.get(name, set())]
        if lacking and has_mode:
            lint.hit(
                display_path(dump_path),
                "FAM-GATE-08",
                f"no {', '.join(lacking)} case",
                command=name,
                tool=dump["tool"],
            )
        elif lacking:
            unknown.append(name or dump["tool"])
    if unknown:  # a help walk cannot say which leaves print JSON: say so, never pass or flood
        shown = ", ".join(unknown[:5])
        lint.r.note(
            "info",
            f"{len(unknown)} leaves have no cases; output mode unknown (first five: {shown})",
            rule="FAM-GATE-08",
        )
    if not has_mode:
        lint.r.missing("FAM-GATE-08", "field output_mode lost")
        lint.skip_ran.add("FAM-GATE-08")
    for name in sorted(set(seen) - known):
        lint.hit(
            display_path(cases_path),
            "FAM-GATE-08",
            f"case names command {name!r}, which the dump does not have",
            command=name,
            tool=dump["tool"],
        )


def split_binary(argv: list[str]) -> tuple[list[str], list[str]]:
    """Split argv at the first --; the rest is the binary and its arguments."""
    return (argv[: argv.index("--")], argv[argv.index("--") + 1 :]) if "--" in argv else (argv, [])


def main(argv: list[str]) -> int:
    argv, binary = split_binary(argv)
    parser = Parser(prog="json_sample_lint.py", description=__doc__.split("\n\n", 1)[0])
    add_common(parser)
    parser.add_argument("--tool", metavar="NAME", help="the emitting tool, for registry lookups")
    parser.add_argument(
        "--cases", type=pathlib.Path, metavar="PATH", help="cases.toml; the binary follows --"
    )
    parser.add_argument(
        "--surface", type=pathlib.Path, metavar="DUMP", help="surface.json for FAM-GATE-08"
    )
    parser.add_argument(
        "--timeout", default="10s", metavar="DURATION", help="per case, <n>ms, <n>s or <n>m"
    )
    parser.add_argument("samples", nargs="*", type=pathlib.Path, metavar="SAMPLE")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    fmt = output_format(args)
    timeout = parse_duration(args.timeout)
    if not args.samples and not args.cases:
        raise Usage("no input: pass SAMPLE files or --cases PATH with a binary after --")
    if args.cases and not binary:
        raise Usage("--cases needs the binary after --")
    vocab = load_vocabulary(args.vocabulary)
    exemptions = Exemptions(args.exemptions, args.today)
    report = Report(DECIDES)
    tool = args.tool
    if args.cases and not tool:
        tool = load_cases(args.cases).get("tool")
    lint = Lint(report, vocab, tool)
    lint.declare(bool(args.cases), bool(args.cases and args.surface))
    report.fidelity.append(
        fidelity_line(None, "cases" if args.cases else "json", len(args.samples))
    )
    for sample in args.samples:
        shown = display_path(sample)
        try:
            data = sample.read_bytes()
        except OSError as err:
            raise Usage(f"{shown}: cannot read: {err.strerror}", "invalid_input") from None
        spec = next(
            (
                m["spec"]
                for m in lint.mirrors
                if fnmatch.fnmatch(shown, m["match"]) or fnmatch.fnmatch(sample.name, m["match"])
            ),
            None,
        )
        if spec:
            report.skip(shown, f"borrowed: {spec}")
        elif sample.suffix == ".jsonl":
            lint.lint_stream(shown, data)
        else:
            lint.lint_document(shown, data)
    if args.cases:
        lint_cases(lint, args.cases, binary, timeout, args.surface)
    lint.finish()
    lint.fold()
    report.ran -= lint.skip_ran
    exemptions.apply(report, {tool or ""})
    return report.emit(fmt, args.must_only)


def self_test() -> int:
    root = materialize_fixtures("json_sample_lint")
    cases = sorted(p for p in root.iterdir() if p.is_dir()) if root.is_dir() else []
    if not cases:
        raise Usage(f"no fixtures under {display_path(root)}", "invalid_input")
    failures, red, green = [], set(), set()
    with tempfile.TemporaryDirectory() as home:
        env = child_env(home)
        for case in cases:
            spec = read_toml(case / "case.toml")
            stub = [sys.executable, "-I", "-c", STUB_CLI, str(case)]
            argv = [a for item in spec["argv"] for a in (stub if item == "{stub}" else [item])]
            lead = [] if spec.get("plain") else ["--format", "json"]
            done = subprocess.run(  # noqa: S603 - this script under the running interpreter
                [
                    sys.executable,
                    "-I",
                    str(pathlib.Path(__file__).resolve()),
                    *lead,
                    "--today",
                    "2026-12-11",
                    *argv,
                ],
                cwd=case,
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                check=False,
            )
            out = done.stdout.decode("utf-8", "replace")
            diffs = (
                []
                if done.returncode == spec["exit_code"]
                else [f"exit {done.returncode}, want {spec['exit_code']}"]
            )
            if spec.get("plain"):
                lines = out.splitlines()
                diffs += [f"missing {s!r}" for s in spec.get("stdout_contains", []) if s not in out]
                if (
                    len(lines) < 2
                    or not lines[-2].startswith("ran: ")
                    or not lines[-1].startswith("did not run: ")
                ):
                    diffs.append("plain output does not end with ran: and did not run:")
            elif done.returncode != EXIT_USAGE:
                notes = strict_loads(done.stdout)
                found = {f["rule"] for f in notes["findings"]}
                names = {
                    t: {n["rule"] for n in notes["notes"] if n["type"] == t}
                    for t in ("ran", "did_not_run")
                }
                if found != set(spec["rules"]):
                    diffs.append(f"rules {sorted(found)}, want {sorted(spec['rules'])}")
                diffs += [f"{r} not in ran" for r in spec.get("ran", []) if r not in names["ran"]]
                if "count" in spec and len(notes["findings"]) != spec["count"]:
                    diffs.append(f"{len(notes['findings'])} findings, want {spec['count']}")
                text = " ".join(f["message"] for f in notes["findings"])
                diffs += [
                    f"no message with {m!r}" for m in spec.get("message", []) if m not in text
                ]
                diffs += [
                    f"{r} not in did not run"
                    for r in spec.get("did_not_run", [])
                    if r not in names["did_not_run"]
                ]
            if diffs:
                failures.append(f"FAIL {case.name}: {'; '.join(diffs)}")
            if case.name.endswith("-red"):
                red.add(case.name[:-4].upper())
            elif case.name.endswith("-green"):
                green.add(case.name[:-6].upper())
    uncovered = [r for r in DECIDES if r not in red or r not in green]
    failures += [f"FAIL coverage: {r} lacks a red or green case" for r in uncovered]
    write_stdout("".join(f"{line}\n" for line in failures))
    passed = len(cases) - sum(1 for line in failures if not line.startswith("FAIL coverage"))
    write_stdout(
        f"self-test: {passed} cases passed, {len(DECIDES) - len(uncovered)} of {len(DECIDES)} rules covered\n"
    )
    return EXIT_FINDINGS if failures else EXIT_CLEAN


if __name__ == "__main__":
    sys.exit(run(main, sys.argv[1:], "json_sample_lint.py"))
