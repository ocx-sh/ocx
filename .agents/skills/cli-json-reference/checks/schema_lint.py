#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Lint the JSON Schemas listed in contract.toml, with no validator.

    schema_lint.py [--contract PATH] [--vocabulary PATH] [--exemptions PATH] [--today YYYY-MM-DD]
                   [--format plain|json] [--json] [--must-only] [SCHEMA...]
    schema_lint.py --self-test

Decides: dialect, $id, closedness by class, the keyword walk, descriptions, the LLM-portable
profile, names and units in schemas, report and error envelope shape, config keys and manifest
completeness. Rules: JSCH-01, 02, 08, 09, 10, 11, 12 (key walk), 14, 18 (profile), 22, 23 (local
refs), 24; JDOC-NAME-01, 06, 08, 10, 13, 14, 15 (schema), 16, 18, 23; JDOC-SHAPE-02, 03 (info
only), 08, 09, 15, 16, 25, 29 (schema halves); JDOC-EVO-02, 08 (marking), 28; SEAM-03, 04;
FAM-VOC-03 (schema keys), 20; FAM-GATE-14 (manifest).

Without SCHEMA operands every manifest entry is linted. A SCHEMA outside the manifest runs only
the rules that need no manifest key; the others print under "did not run: (contract)". A
`borrowed` entry runs JSCH-22 and JSCH-23 and is listed under "skipped".

Does not decide: instance validity (JSCH-07, JSCH-17, FAM-GATE-19 need a pinned validator), Ajv
compilation (JSCH-12 second half), remote $ref resolution (prints "did not run: JSCH-23
(network)"), generated-golden equality (JSCH-06), derived-profile equality (JSCH-18), the JSCH-08
class public-wire (a reading heuristic), the 5000-property, 1000-enum and 120000-character caps of
JSCH-18, and change over time (schema_diff.py).

Fails on MUST and SHOULD findings; --must-only fails on MUST only.
Exit 0 clean, 1 findings, 2 usage error or broken input.
"""

from __future__ import annotations

import argparse
import fnmatch
import os
import pathlib
import re
import subprocess
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # noqa: PTH100, PTH120 - python3 -I drops the script directory
sys.dont_write_bytecode = True

from typing import NamedTuple  # noqa: E402
from urllib.parse import unquote  # noqa: E402

from _common import (  # noqa: E402
    EXIT_CLEAN,
    EXIT_FINDINGS,
    MAX_SAFE_INT,
    Exemptions,
    Parser,
    Report,
    Usage,
    _check_table,
    add_common,
    display_path,
    fidelity_line,
    load_vocabulary,
    materialize_fixtures,
    output_format,
    read_json,
    read_toml,
    run,
    strict_loads,
)

DECIDES = (
    "JSCH-01",
    "JSCH-02",
    "JSCH-08",
    "JSCH-09",
    "JSCH-10",
    "JSCH-11",
    "JSCH-12",
    "JSCH-14",
    "JSCH-18",
    "JSCH-22",
    "JSCH-23",
    "JSCH-24",
    "JDOC-NAME-01",
    "JDOC-NAME-06",
    "JDOC-NAME-08",
    "JDOC-NAME-10",
    "JDOC-NAME-13",
    "JDOC-NAME-14",
    "JDOC-NAME-15",
    "JDOC-NAME-16",
    "JDOC-NAME-18",
    "JDOC-NAME-23",
    "JDOC-SHAPE-02",
    "JDOC-SHAPE-03",
    "JDOC-SHAPE-08",
    "JDOC-SHAPE-09",
    "JDOC-SHAPE-15",
    "JDOC-SHAPE-16",
    "JDOC-SHAPE-25",
    "JDOC-SHAPE-29",
    "JDOC-EVO-02",
    "JDOC-EVO-08",
    "JDOC-EVO-28",
    "SEAM-03",
    "SEAM-04",
    "FAM-VOC-03",
    "FAM-VOC-20",
    "FAM-GATE-14",
)
MUST = frozenset(
    [
        "JSCH-01",
        "JSCH-02",
        "JSCH-08",
        "JSCH-09",
        "JSCH-10",
        "JSCH-18",
        "JSCH-22",
        "JDOC-NAME-01",
        "JDOC-NAME-06",
        "JDOC-NAME-15",
        "JDOC-SHAPE-09",
        "JDOC-SHAPE-25",
        "JDOC-SHAPE-29",
        "FAM-VOC-03",
        "FAM-GATE-14",
    ]
)
DIALECT = "https://json-schema.org/draft/2020-12/schema"
DIALECT_07 = "http://json-schema.org/draft-07/schema#"
KEYWORDS = frozenset(
    [
        "$schema",
        "$id",
        "$ref",
        "$anchor",
        "$dynamicRef",
        "$dynamicAnchor",
        "$vocabulary",
        "$comment",
        "$defs",
        "allOf",
        "anyOf",
        "oneOf",
        "not",
        "if",
        "then",
        "else",
        "dependentSchemas",
        "prefixItems",
        "items",
        "contains",
        "properties",
        "patternProperties",
        "additionalProperties",
        "propertyNames",
        "unevaluatedItems",
        "unevaluatedProperties",
        "type",
        "enum",
        "const",
        "multipleOf",
        "maximum",
        "exclusiveMaximum",
        "minimum",
        "exclusiveMinimum",
        "maxLength",
        "minLength",
        "pattern",
        "maxItems",
        "minItems",
        "uniqueItems",
        "maxContains",
        "minContains",
        "maxProperties",
        "minProperties",
        "required",
        "dependentRequired",
        "title",
        "description",
        "default",
        "deprecated",
        "readOnly",
        "writeOnly",
        "examples",
        "format",
        "contentEncoding",
        "contentMediaType",
        "contentSchema",
    ]
)
KEYWORDS_07 = KEYWORDS | {"definitions", "dependencies", "additionalItems"}
FORMATS = frozenset(
    [
        "date-time",
        "date",
        "time",
        "duration",
        "email",
        "idn-email",
        "hostname",
        "idn-hostname",
        "ipv4",
        "ipv6",
        "uri",
        "uri-reference",
        "iri",
        "iri-reference",
        "uuid",
        "uri-template",
        "json-pointer",
        "relative-json-pointer",
        "regex",
        "int32",
        "int64",
        "float",
        "double",
    ]
)
PORTABLE_KEYWORDS = frozenset(
    [
        "type",
        "properties",
        "required",
        "additionalProperties",
        "items",
        "enum",
        "anyOf",
        "$defs",
        "$ref",
        "title",
        "description",
        "minItems",
        "format",
    ]
)
SMALL_INT_FORMATS = frozenset(["int8", "int16", "int32", "uint8", "uint16", "uint32"])
UNIT_SUFFIXES = ("_bytes", "_ms", "_seconds", "_days", "_count", "_bp", "_ppm", "_percent")
ENVELOPE = frozenset(
    ["schema_version", "truncated", "total", "total_exact", "next_cursor", "warnings", "dry_run"]
)
SNAKE = re.compile(r"^[a-z][a-z0-9]*(_[a-z][a-z0-9]*)*$")
CONFIG_SNAKE = re.compile(r"^[a-z][a-z0-9]*(_[a-z0-9]+)*$")
EXT_KEYWORD = re.compile(r"^x-[a-z0-9]+(-|$)")
DEPRECATED_TEXT = re.compile(r"(?i)^\[?deprecated\]?[:.]? .*(use|instead)")
STRICT_CLASSES = ("input-strict", "lock", "wire", "llm-portable")
OPEN_CLASSES = ("output", "extensible", "input-fleet")
WRITER_CLASSES = ("wire", "lock")
CONTRACT_REQUIRED = {"path", "document", "tool", "direction", "class"}
CONTRACT_OPTIONAL = {
    "role",
    "reader",
    "published",
    "source_format",
    "borrowed",
    "dialect",
    "description_percent",
    "closed_by_bump",
    "null_paths",
}
CONTRACT_ENUMS = (
    ("direction", {"output", "input", "both"}),
    (
        "class",
        {"input-strict", "input-fleet", "lock", "output", "wire", "public-wire", "extensible"}
        | {"llm-portable"},
    ),
    ("role", {"report", "error", "stream", "findings", "config", "provenance", "bundle", "other"}),
    ("reader", {"strict", "tolerant"}),
    ("source_format", {"json", "toml", "yaml"}),
    ("dialect", {"draft-07"}),
)
ROLE_RULES = (
    "JDOC-SHAPE-02",
    "JDOC-SHAPE-03",
    "JDOC-SHAPE-25",
    "JDOC-SHAPE-29",
    "SEAM-03",
    "SEAM-04",
)
MAX_REF_HOPS = 16


class Node(NamedTuple):
    """One visited subschema: where it is, how it was reached, whether it is a condition."""

    s: dict
    ptr: str
    ipath: str | None  # instance pointer; None below $defs, where the position is unknown
    via: str
    cond: bool
    parent: dict | None


def esc(name: str) -> str:
    return name.replace("~", "~0").replace("/", "~1")


def walk(node, ptr="", ipath="", via="root", cond=False, parent=None, out=None) -> list[Node]:  # noqa: PLR0913, PLR0917 - recursion state
    """Every subschema reachable through the keywords of the spec's walk list, each once."""
    out = [] if out is None else out
    if not isinstance(node, dict):
        return out
    out.append(Node(node, ptr, ipath, via, cond, parent))

    def step(child, key, via_, ip, c=cond):
        walk(child, f"{ptr}/{key}", ip, via_, c, node, out)

    def inst(name):
        return None if ipath is None else f"{ipath}/{esc(name)}"

    for key, via_ in (("properties", "property"), ("patternProperties", "pattern")):
        if isinstance(node.get(key), dict):
            for name, child in node[key].items():
                step(child, f"{key}/{esc(name)}", via_, inst(name) if via_ == "property" else ipath)
    for key in ("$defs", "definitions"):
        if isinstance(node.get(key), dict):
            for name, child in node[key].items():
                step(child, f"{key}/{esc(name)}", "def", None)
    if isinstance(node.get("dependentSchemas"), dict):
        for name, child in node["dependentSchemas"].items():
            step(child, f"dependentSchemas/{esc(name)}", "other", ipath)
    for key, via_ in (
        ("allOf", "branch"),
        ("anyOf", "arm"),
        ("oneOf", "arm"),
        ("prefixItems", "tuple"),
    ):
        if isinstance(node.get(key), list):
            for index, child in enumerate(node[key]):
                step(child, f"{key}/{index}", via_, ipath if via_ != "tuple" else inst("*"))
    for key in ("additionalProperties", "unevaluatedProperties", "items", "not", "if", "then"):
        child = node.get(key)
        if isinstance(child, list):  # draft-07 tuple items
            for index, item in enumerate(child):
                step(item, f"{key}/{index}", "tuple", inst("*"))
        elif isinstance(child, dict):
            star = key in ("additionalProperties", "unevaluatedProperties", "items")
            step(
                child,
                key,
                "values" if star else "other",
                inst("*") if star else ipath,
                cond or key in ("not", "if"),
            )
    for key in ("else", "propertyNames", "contains", "unevaluatedItems"):
        if isinstance(node.get(key), dict):
            step(node[key], key, "other", ipath, cond or key == "propertyNames")
    return out


def glob_re(glob: str) -> re.Pattern:
    """A path glob: ** crosses directories, * and ? stay inside one."""
    parts = re.split(r"(\*\*/|\*\*|\*|\?)", glob)
    table = {"**/": "(?:.*/)?", "**": ".*", "*": "[^/]*", "?": "[^/]"}
    return re.compile("".join(table.get(p) or re.escape(p) for p in parts) + r"\Z")


def pointer_match(patterns: list, ipath: str | None) -> bool:
    """RFC 6901 pointer patterns in which a segment * matches any one key or index."""
    if ipath is None:
        return False
    for pattern in patterns:
        want, have = pattern.split("/"), ipath.split("/")
        if len(want) == len(have) and all(w in ("*", h) for w, h in zip(want, have, strict=True)):
            return True
    return False


def load_contract(path: pathlib.Path) -> tuple[list[dict], list[str]]:
    """Read contract.toml: the manifest rows with defaults filled, and the ignore globs."""
    raw = read_toml(path)
    where = display_path(path)
    unknown = sorted(raw.keys() - {"schema_version", "ignore", "schema"})
    if unknown:
        raise Usage(f"{where}: unknown key {', '.join(unknown)}", "invalid_input")
    if raw.get("schema_version") != 1:
        raise Usage(f"{where}: schema_version must be 1", "invalid_input")
    entries, seen = [], set()
    for index, row in enumerate(raw.get("schema", [])):
        _check_table(f"{where}: schema[{index}]", row, CONTRACT_REQUIRED, CONTRACT_OPTIONAL)
        for key, allowed in CONTRACT_ENUMS:
            if key in row and row[key] not in allowed:
                raise Usage(
                    f"{where}: schema[{index}].{key} {row[key]!r} not in {sorted(allowed)}",
                    "invalid_input",
                )
        if row["document"] in seen:
            raise Usage(f"{where}: document {row['document']} repeats", "invalid_input")
        seen.add(row["document"])
        entry = {
            "role": "other",
            "source_format": "json",
            "closed_by_bump": False,
        }
        entry |= {"description_percent": 100, "null_paths": []} | row
        entry["file"] = path.parent / row["path"]
        entries.append(entry)
    return entries, list(raw.get("ignore", []))


class Lint:
    """All rules over one schema document."""

    def __init__(self, report: Report, entry: dict, schema: dict, vocab: dict | None, shared: dict):
        defaults = {"source_format": "json", "closed_by_bump": False, "description_percent": 100}
        entry = {**defaults, "null_paths": [], **entry}
        self.report, self.entry, self.root, self.vocab = report, entry, schema, vocab
        self.shared = shared
        self.disp = display_path(entry["file"])
        self.json = (vocab or {}).get("json", {})
        self.nodes = walk(schema)
        self.props = [
            (n, name, child)
            for n in self.nodes
            if not n.cond
            and isinstance(n.s.get("properties"), dict)
            and not pointer_match(self.json.get("map_paths", []), n.ipath)
            for name, child in n.s["properties"].items()
            if isinstance(child, dict) and not name.startswith("$")
        ]

    # --- plumbing -------------------------------------------------------------------------
    def emit(self, rule: str, ptr: str, message: str) -> None:
        self.report.finding(
            self.disp,
            rule,
            "must" if rule in MUST else "should",
            message,
            pointer=ptr or None,
            tool=self.entry.get("tool"),
        )

    def on(self, rule: str) -> bool:
        self.report.checked(rule)
        return True

    def needs(self, rule: str, key: str) -> bool:
        """True when the manifest key exists; otherwise the rule did not run (contract)."""
        if key in self.entry:
            return True
        self.report.missing(rule, "contract")
        return False

    def registry(self, rule: str) -> bool:
        if self.vocab is None:
            self.report.missing(rule, "registry")
            return False
        return True

    def pointer(self, frag: str):
        if frag == "":
            return self.root
        if not frag.startswith("/"):
            return next((n.s for n in self.nodes if n.s.get("$anchor") == frag[1:]), None)
        cur = self.root
        for part in frag[1:].split("/"):
            key = unquote(part).replace("~1", "/").replace("~0", "~")
            if isinstance(cur, dict) and key in cur:
                cur = cur[key]
            elif isinstance(cur, list) and key.isdigit() and int(key) < len(cur):
                cur = cur[int(key)]
            else:
                return None
        return cur

    def ref_of(self, s) -> str | None:
        """The local $ref of a schema, or of its single allOf wrapper."""
        if not isinstance(s, dict):
            return None
        ref = s.get("$ref")
        if ref is None and isinstance(s.get("allOf"), list) and len(s["allOf"]) == 1:
            return self.ref_of(s["allOf"][0])
        return ref if isinstance(ref, str) and ref.startswith("#") else None

    def deref(self, s):
        for _ in range(MAX_REF_HOPS):
            ref = self.ref_of(s)
            target = self.pointer(ref[1:]) if ref else None
            if not isinstance(target, dict):
                break
            s = target
        return s

    def types(self, s, depth=0) -> set[str]:
        """Types of a schema, its $ref target and its anyOf and oneOf arms."""
        s = self.deref(s)
        if not isinstance(s, dict) or depth > 8:
            return set()
        t = s.get("type")
        out = set([t] if isinstance(t, str) else t if isinstance(t, list) else [])
        for key in ("anyOf", "oneOf"):
            for arm in s[key] if isinstance(s.get(key), list) else []:
                out |= self.types(arm, depth + 1)
        return out

    def own_types(self, s) -> set[str]:
        t = s.get("type")
        return set([t] if isinstance(t, str) else t if isinstance(t, list) else [])

    def kids(self, s) -> list:
        out = list(s["properties"].values()) if isinstance(s.get("properties"), dict) else []
        if isinstance(s.get("items"), dict):
            out.append(s["items"])
        for key in ("anyOf", "oneOf", "allOf"):
            out += s[key] if isinstance(s.get(key), list) else []
        return [k for k in out if isinstance(k, dict)]

    def is_object(self, s) -> bool:
        return "object" in self.own_types(s) or isinstance(s.get("properties"), dict)

    # --- entry point ----------------------------------------------------------------------
    def run(self) -> None:
        cls, role = self.entry.get("class"), self.entry.get("role")
        self.dialect()
        self.ids_refs()
        if self.entry.get("borrowed"):
            self.report.skip(self.disp, f"borrowed: {self.entry['borrowed']}")
            return
        self.closure(cls)
        self.keywords()
        self.descriptions()
        self.names(cls)
        self.units(cls)
        self.envelope(cls, role)
        if cls == "llm-portable":
            self.portable()
        self.manifest_reader()

    # --- JSCH -----------------------------------------------------------------------------
    def dialect(self) -> None:
        declared = self.root.get("$schema")
        want = DIALECT_07 if self.entry.get("dialect") == "draft-07" else DIALECT
        if self.entry.get("class") == "llm-portable" and declared is None:
            return  # the profile transform strips $schema (JSCH-18)
        if self.entry.get("borrowed"):
            return
        self.on("JSCH-01")
        if declared != want:
            self.emit("JSCH-01", "/$schema", f"$schema is {declared!r}; expected {want}")

    def ids_refs(self) -> None:
        root = self.root
        if "published" not in self.entry:
            for rule in ("JSCH-02", "JSCH-03"):
                self.report.missing(rule, "contract key published unset")
        elif self.entry["published"] and not self.entry.get("borrowed"):
            self.on("JSCH-02")
            kind = self.entry["document"].replace("_", "-")
            if not re.fullmatch(
                rf"https://[^/]+/schemas/{re.escape(kind)}/v[1-9][0-9]*\.json",
                str(root.get("$id", "")),
            ):
                self.emit(
                    "JSCH-02",
                    "/$id",
                    f"$id {root.get('$id')!r}; expected https://<host>/schemas/{kind}/v<N>.json",
                )
        self.on("JSCH-22")
        if not {"type", "properties", "$ref", "oneOf", "anyOf"} & root.keys() and "#/" not in str(
            root.get("$comment", "")
        ):
            self.emit(
                "JSCH-22",
                "",
                "root constrains nothing and has no $comment naming its entry pointers",
            )
        base = self.entry["file"].parent
        for n in self.nodes:
            ref = n.s.get("$ref")
            if not isinstance(ref, str):
                continue
            if re.match(r"https?://", ref):
                self.report.missing("JSCH-23", "network")
            elif ref.startswith("#"):
                self.on("JSCH-23")
                if self.pointer(unquote(ref[1:])) is None:
                    self.emit("JSCH-23", n.ptr + "/$ref", f"local $ref {ref} does not resolve")
            elif "://" not in ref and ref.split("#", 1)[0]:
                self.on("JSCH-23")
                if not (base / unquote(ref.split("#", 1)[0])).is_file():
                    self.emit(
                        "JSCH-23", n.ptr + "/$ref", f"$ref file {ref.split('#', 1)[0]} is absent"
                    )

    def closure(self, cls) -> None:
        if not self.needs("JSCH-08", "class"):
            return
        if cls == "public-wire":
            self.report.missing("JSCH-08", "reading heuristic")
            return
        self.on("JSCH-08")
        bump = self.entry["closed_by_bump"]
        for n in self.nodes:
            s = n.s
            if n.cond or not self.is_object(s) or n.via == "branch":
                continue
            closed = (
                s.get("additionalProperties") is False or s.get("unevaluatedProperties") is False
            )
            is_map = "properties" not in s and isinstance(s.get("additionalProperties"), dict)
            if cls in STRICT_CLASSES and not closed and not is_map:
                self.emit(
                    "JSCH-08",
                    n.ptr,
                    f"object is open in class {cls}; expected additionalProperties false",
                )
            elif cls in OPEN_CLASSES and closed and not bump:
                self.emit(
                    "JSCH-08",
                    n.ptr,
                    f"object is closed in class {cls}; expected open unless closed_by_bump",
                )
        self.on("JSCH-09")
        for n in self.nodes:
            branches = n.s.get("allOf")
            if not isinstance(branches, list) or len(branches) < 2:
                continue
            resolved = [self.deref(b) for b in branches]
            for i, b in enumerate(resolved):
                others = [o for j, o in enumerate(resolved) if j != i and isinstance(o, dict)]
                if (
                    isinstance(b, dict)
                    and b.get("additionalProperties") is False
                    and any("properties" in o for o in others)
                ):
                    self.emit(
                        "JSCH-09",
                        f"{n.ptr}/allOf/{i}",
                        "allOf branch is closed with additionalProperties false beside a branch that declares properties; close the composing node with unevaluatedProperties",
                    )

    def keywords(self) -> None:
        self.on("JSCH-12")
        known = KEYWORDS_07 if self.entry.get("dialect") == "draft-07" else KEYWORDS
        self.on("JSCH-11")
        self.on("JSCH-24")
        fmt = self.entry["source_format"]
        null_paths = self.entry["null_paths"]
        self.on("JSCH-10")
        for n in self.nodes:
            s = n.s
            for key in s:
                if key not in known and not EXT_KEYWORD.match(key):
                    self.emit(
                        "JSCH-12",
                        f"{n.ptr}/{esc(key)}",
                        f"keyword {key!r} is outside the dialect and not x-<owner> prefixed",
                    )
            if isinstance(s.get("format"), str) and s["format"] not in FORMATS:
                self.emit(
                    "JSCH-11",
                    f"{n.ptr}/format",
                    f"format {s['format']!r} is outside the 2020-12 registry",
                )
            if isinstance(s.get("enum"), list):
                seen: dict[str, str] = {}
                for v in s["enum"]:
                    if isinstance(v, str):
                        norm = re.sub(r"[-_ ]", "", v.lower())
                        if norm in seen and seen[norm] != v:
                            self.emit(
                                "JSCH-24",
                                f"{n.ptr}/enum",
                                f"enum members {seen[norm]!r} and {v!r} are equal once normalised",
                            )
                        seen.setdefault(norm, v)
            nulls = "null" in self.own_types(s) or ("default" in s and s["default"] is None)
            if (
                fmt != "json"
                and nulls
                and not (fmt == "yaml" and pointer_match(null_paths, n.ipath))
            ):
                self.emit("JSCH-10", n.ptr, f"null in a {fmt} source schema")

    def descriptions(self) -> None:
        self.on("JSCH-14")
        if not (
            isinstance(self.root.get("title"), str)
            and isinstance(self.root.get("description"), str)
        ):
            self.emit("JSCH-14", "", "root lacks title or description")
        todo = [(f"{n.ptr}/properties/{esc(name)}", c) for n, name, c in self.props]
        for n in self.nodes:
            if n.cond:
                continue
            for key in ("anyOf", "oneOf"):
                for i, arm in enumerate(n.s[key] if isinstance(n.s.get(key), list) else []):
                    if isinstance(arm, dict) and ("const" in arm or "enum" in arm):
                        todo.append((f"{n.ptr}/{key}/{i}", arm))

        def described(s) -> bool:
            for cand in (s, self.deref(s)):
                if (
                    isinstance(cand, dict)
                    and isinstance(cand.get("description"), str)
                    and cand["description"].strip()
                ):
                    return True
            return False

        missing = [ptr for ptr, c in todo if not described(c)]
        pct = 100 if not todo else 100 * (len(todo) - len(missing)) // len(todo)
        self.report.note(
            "info",
            f"coverage {pct}% ({len(todo) - len(missing)} of {len(todo)})",
            rule="JSCH-14",
            path=self.disp,
        )
        if pct < self.entry["description_percent"]:
            self.emit(
                "JSCH-14",
                missing[0],
                f"{len(missing)} of {len(todo)} describable nodes lack a description; coverage {pct}%, need {self.entry['description_percent']}%",
            )

    def portable(self) -> None:
        self.on("JSCH-18")
        root = self.root
        if root.get("type") != "object" or "anyOf" in root:
            self.emit("JSCH-18", "", "root must be type object with no anyOf")
        for n in self.nodes:
            s, p = n.s, n.ptr
            for key in s:
                if key not in PORTABLE_KEYWORDS:
                    self.emit(
                        "JSCH-18",
                        f"{p}/{esc(key)}",
                        f"keyword {key!r} is outside the portable profile",
                    )
            if "additionalProperties" in s and s["additionalProperties"] is not False:
                self.emit(
                    "JSCH-18", f"{p}/additionalProperties", "additionalProperties must be false"
                )
            if "null" in self.own_types(s):
                self.emit("JSCH-18", p, "null type is outside the portable profile")
            if "anyOf" in s and ("type" in s or "properties" in s):
                self.emit("JSCH-18", p, "anyOf beside type or properties")
            if "minItems" in s and s["minItems"] not in (0, 1):
                self.emit("JSCH-18", f"{p}/minItems", "minItems must be 0 or 1")
            if "format" in s and s["format"] not in ("date-time", "date", "time"):
                self.emit(
                    "JSCH-18",
                    f"{p}/format",
                    f"format {s['format']!r} is outside the portable profile",
                )
            if isinstance(s.get("$ref"), str) and not s["$ref"].startswith("#"):
                self.emit("JSCH-18", f"{p}/$ref", "non-local $ref")
            if isinstance(s.get("properties"), dict):
                absent = sorted(set(s["properties"]) - set(s.get("required", [])))
                if absent:
                    self.emit("JSCH-18", p, f"properties not in required: {', '.join(absent)}")
        if self.cyclic(root, ()):
            self.emit("JSCH-18", "", "recursive $ref")
        elif self.depth(root, ()) > 10:
            self.emit("JSCH-18", "", "nesting deeper than 10 levels")

    def cyclic(self, s, active) -> bool:
        ref = s.get("$ref") if isinstance(s, dict) else None
        if isinstance(ref, str) and ref.startswith("#"):
            target = self.pointer(ref[1:])
            return ref in active or (
                isinstance(target, dict) and self.cyclic(target, (*active, ref))
            )
        return isinstance(s, dict) and any(self.cyclic(k, active) for k in self.kids(s))

    def depth(self, s, stack) -> int:
        s = self.deref(s)
        if not isinstance(s, dict) or id(s) in stack:
            return 0
        below = max((self.depth(k, (*stack, id(s))) for k in self.kids(s)), default=0)
        return below + (1 if self.is_object(s) or "array" in self.own_types(s) else 0)

    # --- names ----------------------------------------------------------------------------
    def names(self, cls) -> None:
        self.on("JDOC-NAME-01")
        self.on("JDOC-NAME-08")
        self.on("JDOC-NAME-10")
        self.on("JDOC-NAME-13")
        self.on("JDOC-NAME-14")
        if self.registry("FAM-VOC-03"):
            self.on("FAM-VOC-03")
        forbidden = [
            re.compile(p)
            for t in (self.vocab or {}).get("term", [])
            for p in t.get("forbidden", [])
        ]
        flags = {f["name"] for f in (self.vocab or {}).get("flag", [])} | set(
            (self.vocab or {}).get("orphans_allow", [])
        )
        for n, name, c in self.props:
            ptr = f"{n.ptr}/properties/{esc(name)}"
            if not SNAKE.match(name):
                self.emit("JDOC-NAME-01", ptr, f"property name {name!r} is not snake_case")
            if any(f.search(name) for f in forbidden):
                self.emit(
                    "FAM-VOC-03", ptr, f"property name {name!r} is a registered forbidden spelling"
                )
            types = self.types(c)
            if "array" in types and re.search(r"(_list|_array|List|Array)$", name):
                self.emit(
                    "JDOC-NAME-08",
                    ptr,
                    f"array property {name!r} carries a type suffix; rename it to a plural noun",
                )
            if "boolean" in types:
                if re.match(r"(is|has|can|should)_", name):
                    self.emit("JDOC-NAME-10", ptr, f"boolean {name!r} starts with a verb prefix")
                elif name.startswith("no_") and f"--no-{name[3:].replace('_', '-')}" not in flags:
                    self.emit(
                        "JDOC-NAME-10",
                        ptr,
                        f"boolean {name!r} has no --no-{name[3:].replace('_', '-')} flag",
                    )
            eff = self.deref(c)
            fmt = eff.get("format") if isinstance(eff, dict) else None
            if (fmt == "date-time" and not name.endswith("_at")) or (
                fmt == "date" and not name.endswith("_date")
            ):
                self.emit(
                    "JDOC-NAME-13",
                    ptr,
                    f"{fmt} property {name!r} must end in {'_at' if fmt == 'date-time' else '_date'}",
                )
            if name.endswith("_at") and fmt != "date-time":
                self.emit(
                    "JDOC-NAME-13",
                    ptr,
                    f"property {name!r} ends in _at but is not format date-time",
                )
        grouped: set[int] = set()  # const arms reported once, at the node that holds the set
        for n in self.nodes:
            if n.cond:
                continue
            arms = next(
                (n.s[k] for k in ("oneOf", "anyOf") if isinstance(n.s.get(k), list) and n.s[k]), []
            )
            if arms and all(isinstance(a, dict) and "const" in a for a in arms):
                grouped.update(id(a) for a in arms)
                bad = [a["const"] for a in arms if isinstance(a["const"], str)]
                self.set_names(n.ptr, [v for v in bad if not SNAKE.match(v)], "const")
        for n in self.nodes:
            if n.cond or id(n.s) in grouped:
                continue
            for key in ("enum", "const"):
                values = (
                    n.s[key]
                    if key == "enum" and isinstance(n.s.get(key), list)
                    else [n.s[key]]
                    if key in n.s
                    else []
                )
                bad = [v for v in values if isinstance(v, str) and not SNAKE.match(v)]
                self.set_names(f"{n.ptr}/{key}", bad, key)
        stamps = [n for n in self.nodes if n.s.get("format") == "date-time"]
        if len(stamps) > 1:
            self.emit(
                "JDOC-NAME-14",
                stamps[1].ptr,
                f"{len(stamps)} nodes carry format date-time; $ref one timestamp definition",
            )
        self.union_tags()
        self.terms()

    def set_names(self, ptr: str, bad: list, key: str) -> None:
        if bad:
            what = ", ".join(repr(v) for v in bad)
            self.emit("JDOC-NAME-01", ptr, f"{key} values {what} are not snake_case")

    def union_tags(self) -> None:
        self.on("JDOC-NAME-06")
        for n in self.nodes:
            for key in ("oneOf", "anyOf"):
                arms = n.s.get(key)
                if n.cond or not isinstance(arms, list) or len(arms) < 2:
                    continue
                res = [self.deref(a) for a in arms]
                if not all(isinstance(r, dict) and self.is_object(r) for r in res):
                    continue
                for i, r in enumerate(res):
                    tag = (
                        r.get("properties", {}).get("type")
                        if isinstance(r.get("properties"), dict)
                        else None
                    )
                    tag = self.deref(tag) if tag else None
                    ok = (
                        isinstance(tag, dict)
                        and ("const" in tag or len(tag.get("enum", [])) == 1)
                        and "type" in r.get("required", [])
                    )
                    if not ok:
                        kind = (
                            " (discriminates on kind)" if "kind" in r.get("properties", {}) else ""
                        )
                        self.emit(
                            "JDOC-NAME-06",
                            f"{n.ptr}/{key}/{i}",
                            f"union arm lacks a required const type discriminator{kind}",
                        )

    def terms(self) -> None:
        if not self.registry("JDOC-NAME-23"):
            return
        self.on("JDOC-NAME-23")
        for term in self.vocab["term"]:
            for n, name, c in self.props:
                if not any(fnmatch.fnmatchcase(name, pat) for pat in term["canonical"]):
                    continue
                ref = self.ref_of(c)
                target = ref.rsplit("/", 1)[-1] if ref else None
                ptr = f"{n.ptr}/properties/{esc(name)}"
                if term.get("type_ref") and target != term["type_ref"]:
                    self.emit(
                        "JDOC-NAME-23",
                        ptr,
                        f"{name!r} must be a $ref to definition {term['type_ref']!r}",
                    )
                if target:
                    self.shared.setdefault(name, {}).setdefault(target, (self.disp, ptr))

    def units(self, cls) -> None:
        self.on("JDOC-NAME-15")
        self.on("JDOC-NAME-18")
        self.on("FAM-VOC-20")
        unitless = set(self.json.get("unitless_keys", []))
        unit_check = self.registry("JDOC-NAME-16")
        if unit_check:
            self.on("JDOC-NAME-16")
        for n, name, c in self.props:
            ptr = f"{n.ptr}/properties/{esc(name)}"
            eff = self.deref(c)
            types = self.types(c)
            if name.endswith("_ms") and not (
                "integer" in types and isinstance(eff, dict) and eff.get("minimum", -1) >= 0
            ):
                self.emit(
                    "JDOC-NAME-15", ptr, f"{name!r} must be an integer with minimum 0 or more"
                )
            marker = name == "pid" or name.endswith(("_version", "_id", "_number", "_index"))
            if types & {"integer", "number"}:
                self.on("JDOC-NAME-16")
                if self.entry.get("role") == "config" or marker:
                    pass  # config keys follow SEAM-03; markers and ids are not quantities
                elif name.startswith("num_"):
                    self.emit("JDOC-NAME-16", ptr, f"{name!r}: name counts with _count, never num_")
                elif unit_check and not name.endswith(UNIT_SUFFIXES) and name not in unitless:
                    self.emit(
                        "JDOC-NAME-16",
                        ptr,
                        f"quantity {name!r} ends in no unit suffix and is not a unitless key",
                    )
            if name.endswith("_url") and not (isinstance(eff, dict) and eff.get("format") == "uri"):
                self.emit("FAM-VOC-20", ptr, f"{name!r} lacks format uri")
            if name.endswith("_ref") and "object" not in types:
                self.emit("FAM-VOC-20", ptr, f"{name!r} must be an object")
            if (
                name.endswith(("_path", "_dir"))
                and "$ref" not in c
                and self.own_types(c) == {"string"}
                and not {"pattern", "format", "enum", "const"} & c.keys()
            ):
                self.emit(
                    "FAM-VOC-20",
                    ptr,
                    f"{name!r} is a bare string; use a $ref to the path definition",
                )
        has_class = self.needs("JDOC-NAME-15", "class")
        for n in self.nodes:
            s = n.s
            if (
                has_class
                and not n.cond
                and s.get("format") == "duration"
                and "string" in self.own_types(s)
                and self.entry["class"] in ("output", "wire")
            ):
                self.emit(
                    "JDOC-NAME-15",
                    n.ptr,
                    "duration string in an output or wire schema; use an integer _ms, _seconds or _days",
                )
            if (
                n.cond
                or "integer" not in self.own_types(s)
                or "const" in s
                or "enum" in s
                or s.get("format") in SMALL_INT_FORMATS
            ):
                continue
            key = n.ptr.rsplit("/", 2)
            if len(key) == 3 and key[1] == "properties" and key[2] in {"exit_code", *unitless}:
                continue
            top = s.get("maximum", s.get("exclusiveMaximum"))
            low = s.get("minimum", s.get("exclusiveMinimum"))
            if not (isinstance(top, int | float) and top <= MAX_SAFE_INT):
                self.emit(
                    "JDOC-NAME-18", n.ptr, f"integer node has no maximum of {MAX_SAFE_INT} or less"
                )
            elif not (isinstance(low, int | float) and low >= -MAX_SAFE_INT):
                self.emit(
                    "JDOC-NAME-18", n.ptr, f"integer node has no minimum of -{MAX_SAFE_INT} or more"
                )

    # --- envelope, errors, config ---------------------------------------------------------
    def envelope(self, cls, role) -> None:
        writer = cls in WRITER_CLASSES
        if self.needs("JDOC-SHAPE-08", "class"):
            self.on("JDOC-SHAPE-08")
            self.on("JDOC-SHAPE-09")
        for n, name, c in self.props:
            ptr = f"{n.ptr}/properties/{esc(name)}"
            required = name in n.s.get("required", [])
            types = self.types(c)
            toml = (
                self.entry.get("source_format") == "toml"
            )  # TOML has no null: the rule is for JSON
            if writer and not toml and "array" in types and (not required or "null" in types):
                self.emit("JDOC-SHAPE-08", ptr, f"array {name!r} must be required and not nullable")
            if writer and ("boolean" in types or name.endswith("_count")) and not required:
                self.emit("JDOC-SHAPE-09", ptr, f"{name!r} must be required")
        self.on("JDOC-SHAPE-15")
        self.on("JDOC-SHAPE-16")
        if (
            self.entry.get("class") != "llm-portable"
        ):  # JSCH-18 pins the marker as a one-element enum
            self.on("JDOC-EVO-02")
        self.on("JDOC-EVO-08")
        self.on("JDOC-EVO-28")
        for n, name, c in self.props:
            ptr = f"{n.ptr}/properties/{esc(name)}"
            eff = self.deref(c)
            if name == "next_cursor" and (
                self.own_types(eff) != {"string"} or eff.get("minLength", 0) < 1
            ):
                self.emit(
                    "JDOC-SHAPE-15",
                    ptr,
                    "next_cursor must be a non-nullable string with minLength 1",
                )
            if name == "capabilities":
                items = self.deref(eff.get("items", {})) if isinstance(eff, dict) else {}
                if (
                    "array" not in self.own_types(eff)
                    or self.own_types(items) != {"string"}
                    or "enum" in items
                ):
                    self.emit("JDOC-EVO-28", ptr, "capabilities must be an array of plain strings")
        props = (
            self.root.get("properties", {}) if isinstance(self.root.get("properties"), dict) else {}
        )
        if "dry_run" in props:
            nested = [n for n, name, _ in self.props if name == "dry_run" and n.s is not self.root]
            for n in nested:
                self.emit(
                    "JDOC-SHAPE-16",
                    f"{n.ptr}/properties/dry_run",
                    "dry_run also appears nested; keep it at the root only",
                )
        if "schema_version" in props and self.entry.get("class") != "llm-portable":
            sv = props["schema_version"]
            if not (
                isinstance(sv, dict)
                and sv.get("type") == "integer"
                and isinstance(sv.get("const"), int)
            ):
                self.emit(
                    "JDOC-EVO-02",
                    "/properties/schema_version",
                    'schema_version must be {"type": "integer", "const": N}',
                )
        for n in self.nodes:
            s = n.s
            text = s.get("description") if isinstance(s.get("description"), str) else ""
            if s.get("deprecated") is True and not DEPRECATED_TEXT.match(text):
                self.emit(
                    "JDOC-EVO-08",
                    n.ptr,
                    "deprecated true without a description naming the replacement",
                )
            elif s.get("deprecated") is not True and DEPRECATED_TEXT.match(text):
                self.emit(
                    "JDOC-EVO-08", n.ptr, "description says deprecated but deprecated is not true"
                )
        self.role_rules(role, props)

    def role_rules(self, role, props) -> None:
        if role is None or role == "bundle":
            for rule in ROLE_RULES:
                self.report.missing(rule, "contract")
            return
        if role == "report":
            for rule in ("JDOC-SHAPE-02", "JDOC-SHAPE-03", "JDOC-SHAPE-29"):
                self.on(rule)
            arrays = [k for k, v in props.items() if "array" in self.types(v)]
            others = [k for k, v in props.items() if k not in ENVELOPE and k not in arrays]
            if len(arrays) == 1 and not others and arrays[0] != "items":
                self.emit(
                    "JDOC-SHAPE-02",
                    f"/properties/{esc(arrays[0])}",
                    f"sole collection is {arrays[0]!r}; name it items",
                )
            if "command" in props:
                self.report.note(
                    "info",
                    "report root carries command; leave it to errors and stream records",
                    rule="JDOC-SHAPE-03",
                    path=self.disp,
                )
            if "error" in props:
                self.emit("JDOC-SHAPE-29", "/properties/error", "report root declares error")
        elif role == "error":
            self.on("JDOC-SHAPE-25")
            for n in self.nodes:
                if "null" in self.own_types(n.s):
                    self.emit("JDOC-SHAPE-25", n.ptr, "null type in an error schema")
            err = self.deref(props.get("error", {}))
            inner = (
                err.get("properties", {})
                if isinstance(err, dict) and isinstance(err.get("properties"), dict)
                else {}
            )
            lacking = [k for k in ("kind", "message", "retryable", "context") if k not in inner]
            if lacking or {"exit", "code"} & inner.keys():
                self.emit(
                    "JDOC-SHAPE-25",
                    "/properties/error",
                    f"error object lacks {lacking or 'nothing'} or declares exit or code",
                )
        elif role == "config":
            self.on("SEAM-03")
            self.on("SEAM-04")
            orphans = set((self.vocab or {}).get("orphans_allow", []))
            for n in self.nodes:
                names = (
                    list(n.s["properties"])
                    if isinstance(n.s.get("properties"), dict) and not n.cond
                    else []
                )
                groups: dict[str, list[str]] = {}
                for name in names:
                    groups.setdefault(re.sub(r"[-_]", "", name.lower()), []).append(name)
                    if not CONFIG_SNAKE.match(name):
                        self.emit(
                            "SEAM-03",
                            f"{n.ptr}/properties/{esc(name)}",
                            f"config key {name!r} is not snake_case",
                        )
                    if re.search(r"(^|[-_.])no[-_]", name) and self.registry("SEAM-04"):
                        flag = "--no-" + re.split(r"no[-_]", name, maxsplit=1)[1].replace("_", "-")
                        if flag not in orphans:
                            self.emit(
                                "SEAM-04",
                                f"{n.ptr}/properties/{esc(name)}",
                                f"negated config key {name!r}; use the positive key set to false",
                            )
                for same in groups.values():
                    if len(same) > 1:
                        self.emit(
                            "SEAM-03",
                            n.ptr,
                            f"config keys {same} collide once case, - and _ are removed",
                        )

    def manifest_reader(self) -> None:
        e = self.entry
        if "class" not in e or e.get("direction") not in ("input", "both"):
            return
        self.on("FAM-GATE-14")
        closed = (
            self.root.get("additionalProperties") is False
            or self.root.get("unevaluatedProperties") is False
        )
        if not closed and "reader" not in e:
            self.emit(
                "FAM-GATE-14",
                "",
                f"{e['direction']} schema root is open and the entry has no reader",
            )


def lint_run(args: argparse.Namespace, report: Report, vocab: dict | None) -> set[str]:
    """Load the manifest and schemas, lint each, return the tool names in the run."""
    entries, ignore, base = [], [], None
    if args.contract:
        entries, ignore = load_contract(args.contract)
        base = args.contract.parent
    elif not args.schemas:
        raise Usage("pass --contract or at least one SCHEMA")
    if args.schemas:
        wanted = {p.resolve() for p in args.schemas}
        picked = [e for e in entries if e["file"].resolve() in wanted]
        known = {e["file"].resolve() for e in picked}
        entries = picked + [{"file": p} for p in args.schemas if p.resolve() not in known]
    shared: dict = {}
    for entry in entries:
        schema = read_json(entry["file"])
        if not isinstance(schema, dict):
            raise Usage(f"{display_path(entry['file'])}: root is not an object", "invalid_input")
        Lint(report, entry, schema, vocab, shared).run()
        if "class" not in entry:
            report.missing("FAM-GATE-14", "contract")
    for name, targets in sorted(shared.items()):
        if len(targets) > 1:
            path, ptr = next(iter(targets.values()))
            report.finding(
                path,
                "JDOC-NAME-23",
                "should",
                f"key {name!r} maps to {len(targets)} different $ref targets: {', '.join(sorted(targets))}",
                pointer=ptr,
            )
    if base is not None and not args.schemas:
        report.checked("FAM-GATE-14")
        listed = {e["file"].resolve() for e in entries}
        globs = [glob_re(g) for g in ignore]
        for found in sorted(base.rglob("*.schema.json")):
            rel = found.relative_to(base).as_posix()
            if found.resolve() not in listed and not any(g.match(rel) for g in globs):
                report.finding(
                    display_path(found),
                    "FAM-GATE-14",
                    "must",
                    "schema file is not listed in the manifest and no ignore glob matches",
                )
    report.fidelity.append(fidelity_line(None, "schemas", len(entries)))
    return {e["tool"] for e in entries if "tool" in e}


SELF_ENV = {"NO_COLOR": "1", "PATH": os.environ.get("PATH", "")}


def self_test() -> int:
    """Run every fixture case in a child process and compare the report to case.toml."""
    root = materialize_fixtures("schema_lint")
    cases = (
        sorted(p for p in root.glob("*") if (p / "case.toml").is_file()) if root.is_dir() else []
    )
    if not cases:
        raise Usage(f"no fixture cases under {display_path(root)}", "invalid_input")
    names = {c.name for c in cases}
    failures = 0
    for case in cases:
        spec = tomllib.loads((case / "case.toml").read_text(encoding="utf-8"))
        argv = [sys.executable, "-I", str(pathlib.Path(__file__).resolve()), *spec["argv"]]
        if not spec.get("plain"):
            argv += ["--format", "json"]
        argv += ["--today", "2026-12-11"]
        done = subprocess.run(  # noqa: S603 - this script under sys.executable
            argv,
            cwd=case,
            capture_output=True,
            env=SELF_ENV,
            stdin=subprocess.DEVNULL,
            timeout=60,
            check=False,
        )
        diff = []
        if done.returncode != spec["exit_code"]:
            diff.append(f"exit {done.returncode}, expected {spec['exit_code']}")
        out = done.stdout.decode("utf-8", "replace")
        if spec["exit_code"] != 2 and not diff:
            if spec.get("plain"):
                lines = out.splitlines()
                if not (
                    lines
                    and lines[0].startswith("fidelity: ")
                    and lines[-2].startswith("ran: ")
                    and lines[-1].startswith("did not run: ")
                ):
                    diff.append("plain report lacks the fidelity, ran and did not run lines")
                diff += [f"missing {s!r}" for s in spec.get("stdout_contains", []) if s not in out]
            else:
                doc = strict_loads(done.stdout)
                got = {f["rule"] for f in doc["findings"]}
                ran = {n["rule"] for n in doc["notes"] if n["type"] == "ran"}
                skipped = {n["rule"] for n in doc["notes"] if n["type"] == "did_not_run"}
                if got != set(spec["rules"]):
                    diff.append(f"rules {sorted(got)}, expected {spec['rules']}")
                if "count" in spec and len(doc["findings"]) != spec["count"]:
                    diff.append(f"{len(doc['findings'])} findings, expected {spec['count']}")
                text = " ".join(f["message"] for f in doc["findings"])
                diff += [f"no message with {m!r}" for m in spec.get("message", []) if m not in text]
                if not set(spec.get("ran", [])) <= ran:
                    diff.append(f"ran lacks {sorted(set(spec['ran']) - ran)}")
                if not set(spec.get("did_not_run", [])) <= skipped:
                    diff.append(f"did not run lacks {sorted(set(spec['did_not_run']) - skipped)}")
        if diff:
            failures += 1
            print(f"FAIL {case.name}: {'; '.join(diff)}")
    uncovered = [
        r
        for r in DECIDES
        if f"{r.lower()}-green" not in names
        or not ({f"{r.lower()}-red", f"{r.lower()}-info"} & names)
    ]
    if uncovered:
        print(f"no red case and green twin for: {', '.join(uncovered)}")
    print(
        f"self-test: {len(cases) - failures} cases passed, {len(DECIDES) - len(uncovered)} of {len(DECIDES)} rules covered"
    )
    return EXIT_FINDINGS if failures or uncovered else EXIT_CLEAN


def main(argv: list[str]) -> int:
    parser = Parser(prog="schema_lint.py", description=__doc__.split("\n\n", 1)[0])
    add_common(parser)
    parser.add_argument(
        "--contract", type=pathlib.Path, metavar="PATH", help="contract.toml, the schema manifest"
    )
    parser.add_argument("schemas", nargs="*", type=pathlib.Path, metavar="SCHEMA")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    fmt = output_format(args)
    vocab = load_vocabulary(args.vocabulary)
    exemptions = Exemptions(args.exemptions, args.today)
    report = Report(DECIDES)
    tools = lint_run(args, report, vocab)
    exemptions.apply(report, tools)
    return report.emit(fmt, args.must_only)


if __name__ == "__main__":
    sys.exit(run(main, sys.argv[1:], "schema_lint.py"))
