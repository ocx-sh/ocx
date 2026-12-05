#!/usr/bin/env python3
"""Offline lint for Prometheus alert rule files (TEL-DASH-08, TEL-DASH-09, TEL-DASH-11).

    python3 -I burn_lint.py PATH...     PATH is a file or a directory (walked for *.rules.yml, *.rules.yaml)
    python3 -I burn_lint.py --self-test

Reads rule files with a small built-in YAML subset reader (block maps and
sequences, flow maps on one line, quoted scalars, | and > block scalars), so it
needs no PyYAML. Prints one line per finding and nothing on a clean run.
A multi-document file (--- between documents) is split and every document with rule groups is linted.
Reads `groups` and, for kind PrometheusRule, `spec.groups`. A clean run prints nothing on stdout and
`linted N alerts` on stderr; a clean run that linted no alert at all exits 2.
Exit 0 clean, 1 findings, 2 usage error (missing path, no files) or a file it cannot read
(the lint did not run on it, so the exit is not a finding): an unsupported YAML construct (an
anchor, alias or <<: merge key included), a Helm template ("render first"), or a mapping with no
rule groups ("no rule groups found"). A file whose top level is a list is not a rule file: it is
skipped with a note on stdout and exit 0.

TEL-DASH-08  a burn alert sets for:, or two distinct windows are not in operands joined only by and.
             Burn alert: name has Burn, or its expr has two distinct windows (ratio_rate<window> names,
             rate<window> suffixes, [window] ranges) in and-joined comparisons, or a burn multiplier
             (14.4, 6, 3, 1) times a decimal or parenthesised threshold
TEL-DASH-09  a hand-written ratio alert has no minimum-volume guard (increase >= N)
TEL-DASH-11  severity is not page or ticket, or summary or runbook_question is missing
A group whose name contains "sloth" is generated and exempt from TEL-DASH-09.
"""

from __future__ import annotations

import contextlib
import io
import json
import re
import sys
import tempfile
from pathlib import Path

BLOCK_HEADS = ("|", "|-", "|+", ">", ">-", ">+")
KEY = re.compile(r"""^("[^"]*"|'[^']*'|[^\s"'{\[#-][^:]*?|-[^\s][^:]*?):(\s|$)""")


def strip_comment(line):
    quote = None
    for k, c in enumerate(line):
        if quote:
            quote = None if c == quote else quote
        elif c in "\"'":
            quote = c
        elif c == "#" and (k == 0 or line[k - 1] in " \t"):
            return line[:k].rstrip()
    return line.rstrip()


def split_top(text, sep):
    parts, depth, quote, cur = [], 0, None, ""
    for c in text:
        if quote:
            quote = None if c == quote else quote
        elif c in "\"'":
            quote = c
        elif c in "{[":
            depth += 1
        elif c in "}]":
            depth -= 1
        elif c == sep and depth == 0:
            parts.append(cur)
            cur = ""
            continue
        cur += c
    return [*parts, cur]


def split_key(text):
    m = KEY.match(text)
    if not m:
        return None
    return scalar(m.group(1)), text[m.end(1) + 1 :].strip()


def scalar(text):
    text = text.strip()
    if text.startswith('"') and text.endswith('"') and len(text) > 1:
        try:
            return json.loads(text)
        except ValueError:
            return text[1:-1]
    if text.startswith("'") and text.endswith("'") and len(text) > 1:
        return text[1:-1].replace("''", "'")
    if text.startswith("{") and text.endswith("}"):
        pairs = (split_key(p.strip()) for p in split_top(text[1:-1], ",") if p.strip())
        return {k: scalar(v) for k, v in (p for p in pairs if p)}
    if text.startswith("[") and text.endswith("]"):
        return [scalar(p) for p in split_top(text[1:-1], ",") if p.strip()]
    return text


class Unsupported(ValueError):
    pass


class Skip(ValueError):
    """A file the lint did not run on, with the full message to print."""


def no_alias(text, where):
    if text.startswith(("&", "*")) or text == "<<":
        raise Unsupported(f"{where}: anchor, alias or merge key {text[:20]!r}")


class Reader:
    def __init__(self, text):
        self.raw = text.splitlines()
        while self.raw and (
            not strip_comment(self.raw[0]).strip() or strip_comment(self.raw[0]) == "---"
        ):
            self.raw.pop(0)
        while self.raw and strip_comment(self.raw[-1]) in ("", "..."):
            self.raw.pop()
        self.i = 0

    def peek(self):
        while self.i < len(self.raw):
            line = strip_comment(self.raw[self.i])
            if line.strip():
                return len(line) - len(line.lstrip(" ")), line.strip()
            self.i += 1
        return None

    def block(self, indent):
        nxt = self.peek()
        if nxt is None or nxt[0] < indent:
            return None
        return self.seq(nxt[0]) if is_dash(nxt[1]) else self.mapping(nxt[0])

    def seq(self, ind):
        out = []
        while (nxt := self.peek()) and nxt[0] == ind and is_dash(nxt[1]):
            rest = nxt[1][1:].lstrip()
            if not rest:
                self.i += 1
                out.append(self.block(ind + 1))
                continue
            width = len(nxt[1]) - len(rest)
            if split_key(rest) and not rest.startswith(("{", "[")):
                self.raw[self.i] = " " * (ind + width) + rest
                out.append(self.mapping(ind + width))
            else:
                self.i += 1
                no_alias(rest, f"line {self.i}")
                out.append(scalar(rest))
        return out

    def mapping(self, ind):
        out = {}
        while (nxt := self.peek()) and nxt[0] == ind and not is_dash(nxt[1]):
            pair = split_key(nxt[1])
            if pair is None:
                raise Unsupported(f"line {self.i + 1}: cannot read {nxt[1]!r}")
            key, val = pair
            self.i += 1
            no_alias(key, f"line {self.i}")
            no_alias(val, f"line {self.i}")
            if val in BLOCK_HEADS:
                out[key] = self.scalar_block(ind, val)
            elif val:
                out[key] = scalar(val)
            else:
                after = self.peek()
                same = after and after[0] == ind and is_dash(after[1])
                out[key] = self.seq(ind) if same else self.block(ind + 1)
        return out

    def scalar_block(self, ind, head):
        body = []
        while self.i < len(self.raw):
            line = self.raw[self.i]
            if line.strip() and len(line) - len(line.lstrip(" ")) <= ind:
                break
            body.append(line)
            self.i += 1
        width = min((len(x) - len(x.lstrip(" ")) for x in body if x.strip()), default=0)
        lines = [x[width:] for x in body]
        return ("\n" if head.startswith("|") else " ").join(lines).strip()


def is_dash(text):
    return text == "-" or text.startswith("- ")


HELM = re.compile(
    r"\{\{-|\{\{\s*(?:\.(?:Values|Release|Chart)|include|template|if|else|end|range|with|define|toYaml|tpl|required)\b"
)


def load(path):
    """Every YAML document of the file, in order; an empty document is None."""
    text = Path(path).read_text(encoding="utf-8")
    if HELM.search(text):
        raise Skip("Helm template: render first, not linted")
    docs, cur = [], []
    for line in [*text.splitlines(), "---"]:
        if strip_comment(line) in ("---", "..."):
            docs.append("\n".join(cur))
            cur = []
        else:
            cur.append(line)
    return [Reader(d).block(0) if d.strip() else None for d in docs]


def windows(expr):
    found = re.findall(r"ratio_rate(\w+)|(?<=[_:])rate(\d+[smhd])\b|\[(\d+[smhd])\]", expr)
    return {a or b or c for a, b, c in found}


def is_burn(name, expr):
    if "Burn" in name or re.search(
        r"(?<![\w.])(?:14\.4|[631])\s*\*\s*(?:\(|\d*\.\d)|(?:\d*\.\d+|\))\s*\*\s*(?:14\.4|[631])(?![\w.])",
        expr,
    ):
        return True
    # two windows held by and-joined comparisons; a volume guard (increase) is not a window
    for chain in split_ops(expr, ("or", "unless")):
        ops = [
            o for o in split_ops(chain, ("and",)) if re.search(r"[<>]", o) and "increase" not in o
        ]
        if len(set().union(*(windows(o) for o in ops))) >= 2 and len(ops) >= 2:
            return True
    return False


def split_ops(text, ops):
    """Split text on the keywords in ops that sit outside parentheses."""
    parts, depth, cur = [], 0, 0
    for m in re.finditer(r"[()]|\b(?:and|or|unless)\b", text):
        depth += {"(": 1, ")": -1}.get(m.group(), 0)
        if depth == 0 and m.group() in ops:
            parts.append(text[cur : m.start()])
            cur = m.end()
    return [*parts, text[cur:]]


def unwrap(text):
    """Inner text when text is one parenthesised group, else None."""
    text, depth = text.strip(), 0
    for i, c in enumerate(text):
        depth += {"(": 1, ")": -1}.get(c, 0)
        if depth == 0:
            return text[1:-1] if text.startswith("(") and i == len(text) - 1 else None
    return None


def and_windows(expr):
    """Largest set of windows that one and-chain of expr holds (or and unless split chains)."""
    best = set()
    for chain in split_ops(expr, ("or", "unless")):
        found = set()
        for operand in split_ops(chain, ("and",)):
            inner = unwrap(operand)
            found |= and_windows(inner) if inner is not None else windows(operand)
        best = max(best, found, key=len)
    return best


def check_rule(group, rule):
    name, expr = rule["alert"], str(rule.get("expr", ""))
    labels, notes = rule.get("labels") or {}, rule.get("annotations") or {}
    out = []
    if is_burn(name, expr):
        if str(rule.get("for", "0")) not in ("0", "0s", "0m"):
            out.append(
                "TEL-DASH-08 burn-rate alert sets for:, drop it (the short window is the reset)"
            )
        if len(and_windows(expr)) < 2:
            out.append(
                f"TEL-DASH-08 needs two distinct windows joined by and (found {sorted(and_windows(expr))})"
            )
    ratio = re.search(r"(?<![A-Za-z])ratio|\)\s*/\s*[a-z(]", expr)
    if ratio and "sloth" not in str(group.get("name", "")) and not re.search(r"increase\w*\s*>=\s*\d+", expr):  # fmt: skip
        out.append(
            "TEL-DASH-09 hand-written ratio alert has no minimum-volume guard (increase >= N)"
        )
    if labels.get("severity") not in ("page", "ticket"):
        out.append("TEL-DASH-11 labels.severity must be page or ticket")
    for field in ("summary", "runbook_question"):
        if not notes.get(field):
            out.append(f"TEL-DASH-11 annotations.{field} missing")
    return [f"{name}: {line}" for line in out]


def lint(path, count=None):
    """Findings for one file; count, a list, receives one entry per alert rule checked."""
    out, found, mapping = [], False, False
    for doc in load(path):
        if isinstance(doc, list):
            continue
        mapping = mapping or bool(doc)
        groups = doc.get("groups") if doc else None
        spec = doc.get("spec") if doc else None
        if (
            groups is None
            and doc
            and doc.get("kind") == "PrometheusRule"
            and isinstance(spec, dict)
        ):
            groups = spec.get("groups")
        if groups is None:
            continue
        found = True
        for group in groups:
            for r in group.get("rules") or []:
                if "alert" in r:
                    out += check_rule(group, r)
                    if count is not None:
                        count.append(r["alert"])
    if not found and mapping:
        raise Skip("no rule groups found, not linted")
    if not found:
        raise Skip("NOTE not a rule file (top level is a list or empty), skipped")
    return out


def files_of(args):
    for a in args:
        p = Path(a)
        if p.is_dir():
            yield from sorted(f for f in p.rglob("*.rules.y*ml") if f.suffix in (".yml", ".yaml"))
        else:
            yield p


def run(args):
    missing = [a for a in args if not Path(a).exists()]
    files = list(files_of(args)) if not missing else []
    if missing or not files:
        print(f"burn_lint: no such path {missing}" if missing else f"burn_lint: no rule files under {args}")  # fmt: skip
        return 2
    bad = unread = notes = 0
    alerts = []
    for f in files:
        try:
            found = [f"{f}:{line}" for line in lint(f, alerts)]
        except Skip as e:
            note = str(e).startswith("NOTE ")
            print(f"{f}: {str(e)[5:] if note else e}")
            unread += not note
            notes += note
            continue
        except (ValueError, AttributeError, TypeError, OSError) as e:
            print(f"{f}: unsupported YAML construct, not linted ({e})")
            unread += 1
            continue
        for line in found:
            print(line)
        bad += len(found)
    print(f"burn_lint: linted {len(alerts)} alerts", file=sys.stderr)
    return 2 if unread else 1 if bad else 2 if not alerts and not notes else 0


def expect(cond, msg):
    if not cond:
        raise SystemExit(f"self-test failed: {msg}")


def self_test():
    doc = Reader("a:\n  - x: 1  # note\n    y: {k: 'v, w', z: \"q\"}\n  - 'plain'\nb: |\n  one\n  two\nc: >\n  fold\n  me\n").block(0)  # fmt: skip
    expect(doc["a"][0] == {"x": "1", "y": {"k": "v, w", "z": "q"}}, f"reader: {doc['a'][0]}")
    expect(
        doc["a"][1] == "plain" and doc["b"] == "one\ntwo" and doc["c"] == "fold me",
        f"reader: {doc}",
    )
    fixtures = Path(__file__).resolve().parent / "fixtures" / "alerts"
    expect(lint(fixtures / "good.rules.yml") == [], f"good.rules.yml must be clean: {lint(fixtures / 'good.rules.yml')}")  # fmt: skip
    for name, needles in {
        "neg2.rules.yml": ("FooBurn: TEL-DASH-08 burn-rate alert sets for:", "FooBurn: TEL-DASH-08 needs two distinct windows", "FooBurn: TEL-DASH-09"),
        "neg.rules.yml": ("NaiveStale: TEL-DASH-11 labels.severity", "NaiveStale: TEL-DASH-11 annotations.summary", "NaiveStale: TEL-DASH-11 annotations.runbook_question"),
        "neg4.rules.yml": ("AOrBurn: TEL-DASH-08 needs two distinct windows", "FastFail: TEL-DASH-08 burn-rate alert sets for:"),
        "neg-runbook.rules.yml": ("NoRunbook: TEL-DASH-11 annotations.runbook_question missing",),
    }.items():  # fmt: skip
        found = lint(fixtures / name)
        for needle in needles:
            expect(any(line.startswith(needle) for line in found), f"{name} must report {needle!r}, got {found}")  # fmt: skip
    with contextlib.redirect_stdout(io.StringIO()):
        status = run([str(fixtures / "neg2.rules.yml")])
    expect(status == 1, "findings must exit 1")
    with contextlib.redirect_stdout(io.StringIO()):
        expect(run([str(fixtures / "missing.yml")]) == 2, "a missing path must exit 2")
        expect(
            run([str(fixtures.parent / "recipes")]) == 2,
            "a directory with no rule files must exit 2",
        )
    for name, needles in {
        "neg5.rules.yml": ("ErrorBudgetFast: TEL-DASH-08 burn-rate alert sets for:",),
        "marker.rules.yml": ("MarkerBurn: TEL-DASH-08 burn-rate alert sets for:",),
    }.items():
        found = lint(fixtures / name)
        for needle in needles:
            expect(
                any(line.startswith(needle) for line in found),
                f"{name} must report {needle!r}, got {found}",
            )
    with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(io.StringIO()) as out:
        bad = Path(tmp) / "x.rules.yml"
        bad.write_text("groups:\n  ???\n", encoding="utf-8")
        expect(
            run([str(bad)]) == 2 and "unsupported YAML construct" in out.getvalue(),
            "unreadable file must exit 2",
        )
    rule = "      - alert: FooBurn\n        expr: a:ratio_rate1h > 1 and a:ratio_rate5m > 1\n        for: 5m\n"
    cases = {  # name: (text, exit, stdout needle)
        "anchor": ("x: &l\n  a: b\ngroups:\n  - name: g\n    rules:\n" + rule, 2, "unsupported YAML construct"),
        "alias": ("groups:\n  - name: g\n    rules:\n" + rule + "        labels: *l\n", 2, "unsupported YAML construct"),
        "merge": ("groups:\n  - name: g\n    rules:\n" + rule + "        labels:\n          <<: x\n", 2, "unsupported YAML construct"),
        "crd": ("apiVersion: v1\nkind: PrometheusRule\nspec:\n  groups:\n    - name: g\n      rules:\n" + rule.replace("      - alert", "        - alert").replace("\n        ", "\n          "), 1, "TEL-DASH-08"),
        "nogroups": ("kind: ConfigMap\ndata:\n  a: b\n", 2, "no rule groups found"),
        "list": ("- a\n- b\n", 0, "not a rule file"),
        "helm": ("{{- if .Values.x }}\ngroups: []\n{{- end }}\n", 2, "Helm template: render first"),
        "multi": ("kind: ConfigMap\n---\ngroups:\n  - name: g\n    rules:\n" + rule, 1, "TEL-DASH-08"),
        "prom-template": ("groups:\n  - name: g\n    rules:\n      - alert: A\n        expr: up == 0\n        labels:\n          severity: page\n        annotations:\n          summary: down {{ $labels.instance }}\n          runbook_question: q\n", 0, ""),
    }  # fmt: skip
    for name, (text, want, needle) in cases.items():
        with (
            tempfile.TemporaryDirectory() as tmp,
            contextlib.redirect_stdout(io.StringIO()) as out,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            f = Path(tmp) / "x.rules.yml"
            f.write_text(text, encoding="utf-8")
            status = run([str(f)])
        expect(status == want and needle in out.getvalue(), f"{name}: exit {status} want {want}, stdout {out.getvalue()!r}")  # fmt: skip
    print("burn_lint self-test ok")
    return 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        sys.exit(self_test())
    if len(sys.argv) < 2 or sys.argv[1] in ("-h", "--help"):
        print(__doc__)
        sys.exit(0 if len(sys.argv) > 1 else 2)
    sys.exit(run(sys.argv[1:]))
