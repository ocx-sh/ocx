#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Decide the argument rules that a surface.json dump and the registry can decide.

surface_lint.py [--vocabulary PATH] [--exemptions PATH] [--today YYYY-MM-DD]
                [--format plain|json] [--json] [--must-only] [DUMP...]
surface_lint.py --self-test

Reads surface.json dumps (see surface_dump.py), the family registry vocabulary.toml and
exemptions.toml. Several dumps of one family are linted together, so the cross-tool rules
see them in one run. Without DUMP only the registry rules run. A tool that vocabulary.toml
does not list is foreign: its hits print as info notes. A field the extractor did not
recover prints under "did not run:", never as a pass.

Decides: ARGS-VAL-01 02 03 04 05 06 08 10 12 13 14 17 18 19 20 23 (08 and 20 are info only);
ARGS-CMD-01 02 03 04 05 06 09 10 11 12 13 16 20 (11 is info only); ARGS-EVO-07 13 15;
SEAM-01 02 16 20 21 22 24; FAM-VOC-01 02 03 04b 05 06 07 09 12 22 23 24 25 26;
JDOC-NAME-02 and JDOC-SHAPE-05 (registry); JDOC-SHAPE-04; FAM-GATE-01 06 25 31.

Does not decide: anything that needs the binary to run (argv probes), the source of the
product, help wording beyond the regexes in the rule rows, change over time (surface_diff.py),
ARGS-VAL-14 on a plain string flag (an unverified note only), the judged halves of
ARGS-CMD-01 and 04 (named role, single operand), and the cross-tool halves of SEAM-01 and
SEAM-02 for a flag whose config key the dump did not recover. FAM-VOC-02, 07 and 12 compare
family tools with each other and each foreign tool with itself.

Fails on MUST and SHOULD findings; --must-only fails on MUST only.
Exit 0 clean, 1 findings, 2 usage error or broken input.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # noqa: PTH100, PTH120 - python3 -I drops the script directory
sys.dont_write_bytecode = True

from _common import (  # noqa: E402
    EXIT_CLEAN,
    EXIT_FINDINGS,
    Exemptions,
    Parser,
    Report,
    Usage,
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
)

DECIDES = (
    "ARGS-VAL-01", "ARGS-VAL-02", "ARGS-VAL-03", "ARGS-VAL-04", "ARGS-VAL-05", "ARGS-VAL-06",
    "ARGS-VAL-08", "ARGS-VAL-10", "ARGS-VAL-12", "ARGS-VAL-13", "ARGS-VAL-14", "ARGS-VAL-17",
    "ARGS-VAL-18", "ARGS-VAL-19", "ARGS-VAL-20", "ARGS-VAL-23",
    "ARGS-CMD-01", "ARGS-CMD-02", "ARGS-CMD-03", "ARGS-CMD-04", "ARGS-CMD-05", "ARGS-CMD-06",
    "ARGS-CMD-09", "ARGS-CMD-10", "ARGS-CMD-11", "ARGS-CMD-12", "ARGS-CMD-13", "ARGS-CMD-16",
    "ARGS-CMD-20",
    "ARGS-EVO-07", "ARGS-EVO-13", "ARGS-EVO-15",
    "SEAM-01", "SEAM-02", "SEAM-16", "SEAM-20", "SEAM-21", "SEAM-22", "SEAM-24",
    "FAM-VOC-01", "FAM-VOC-02", "FAM-VOC-03", "FAM-VOC-04b", "FAM-VOC-05", "FAM-VOC-06",
    "FAM-VOC-07", "FAM-VOC-09", "FAM-VOC-12", "FAM-VOC-22", "FAM-VOC-23", "FAM-VOC-24",
    "FAM-VOC-25", "FAM-VOC-26",
    "JDOC-NAME-02", "JDOC-SHAPE-04", "JDOC-SHAPE-05",
    "FAM-GATE-01", "FAM-GATE-06", "FAM-GATE-25", "FAM-GATE-31",
)  # fmt: skip
MUST_RULES = frozenset(
    {
        "ARGS-VAL-01", "ARGS-VAL-10", "ARGS-VAL-12", "ARGS-VAL-14", "ARGS-CMD-01", "SEAM-01",
        "SEAM-20", "SEAM-22", "FAM-VOC-02", "FAM-VOC-03", "FAM-VOC-05",
    }
)  # fmt: skip
INFO_CAP = 5  # info notes shown per rule and dump; the rest print as one count
INFO_RULES = frozenset({"ARGS-VAL-08", "ARGS-VAL-20", "ARGS-CMD-11"})  # CONSIDER: info notes only
PARSER_KINDS = frozenset(
    {"clap", "argparse_ast", "argparse_runtime", "click_info", "commander_capture", "cobra"}
)
DEFAULT_MARK = re.compile(r"\(default[: )]|\[default:")
TYPED_CROSS = frozenset({"FAM-VOC-02", "FAM-VOC-07"})
RETIRE_PROVENANCE_SKIP = frozenset({"id", "path", "args", "commands", "help_probe", "provenance"})
PASSTHROUGH_NAMES = frozenset({"ARGV", "COMMAND", "CMD"})  # the operand after `--` is a child argv
GENERIC_OPERANDS = frozenset({"IDENTIFIER", "STRING", "VALUE", "ARG", "ARGS", "INPUT"})
OPERAND_CATEGORIES = frozenset(
    {"intrinsic_pair", "program_inputs", "subject_placement", "revision_pathspec"}
)
RENAMED_NEGATION = re.compile(
    r"^--(?:(?:disable|without|skip|enable|dont|not)|no-(?:skip|disable|without|ignore|omit)"
    r"|(?:clear|remove|reset|unset))-(.+)$"
)
TIME_FLAGS = frozenset({"--timeout", "--interval", "--delay", "--ttl", "--wait", "--deadline"})
TIME_TAILS = ("-timeout", "-interval", "-limit")  # a compound name; bare --limit is a count
UNIT_SUFFIX = re.compile(r"-(?:ms|s|sec|secs|seconds|min|minutes|h|hours|d|days)$")
UNIT_NAMES = frozenset({"SECONDS", "SECS", "MS", "DAYS", "HOURS", "MINUTES"})
BOUND_WORDS = re.compile(
    r"\b(?:between|at most|at least|max(?:imum)?|min(?:imum)?|0 to)\b", re.IGNORECASE
)
CHOICE_RE = re.compile(r"^[a-z0-9]+([-_][a-z0-9]+)*$")
REQUIRED_FLAG_NAMES = frozenset(
    {"identifier", "package", "source", "name", "spec", "root", "path", "repo", "host", "pr"}
)
QUERY_FLAGS = frozenset(
    {"--query", "--jq", "--filter", "--template", "--jsonpath", "--go-template", "--select"}
)
GENERIC_VALUE_NAMES = frozenset({"STRING", "INT", "BOOL"})
PAIR_FIELDS = (
    "value_type", "short", "repeatable", "arity", "default_values", "choices", "equals_required"
)  # fmt: skip


class Skip(Exception):
    """A rule cannot run on this dump; the message is the input name for did not run."""


class Partial(Skip):
    """A rule ran a part of itself; the message names the half that could not run."""


def walk(node: dict):
    yield node
    for child in node["commands"]:
        yield from walk(child)


def is_flag(arg: dict) -> bool:
    return bool(arg.get("long") or arg.get("short"))


def is_switch(arg: dict) -> bool:
    return is_flag(arg) and not arg.get("value_name")


def label(arg: dict) -> str:
    return arg.get("long") or arg.get("short") or arg.get("value_name") or arg["id"]


def operands(cmd: dict) -> list[dict]:
    ops = [a for a in cmd["args"] if not is_flag(a) and not a.get("passthrough")]
    return sorted(ops, key=lambda a: a.get("position", 0))


def operand_name(arg: dict) -> str:
    return arg.get("value_name") or arg["id"]


def plural_n(hits: list) -> str:
    return f"{len(hits)} command" + ("" if len(hits) == 1 else "s")


def plural(name: str) -> bool:
    upper = name.upper()
    return upper.endswith("S") and not upper.endswith(("SS", "US", "IS", "AS"))


def glob_match(name: str, patterns: list[str]) -> bool:
    return any(re.fullmatch(re.escape(p).replace(r"\*", ".*"), name) for p in patterns)


class Ctx:
    """One dump with its registry row and the report it writes to."""

    def __init__(self, report: Report, path: pathlib.Path, dump: dict, vocab: dict | None):
        self.report, self.vocab, self.dump = report, vocab, dump
        self.path = display_path(path)
        self.tool = dump["tool"]
        row = family_tool(vocab, self.tool)
        self.family, self.row = row is not None, row or {}
        self.kind = dump["extractor"]["kind"]
        self.root = dump["root"]
        self.cmds = list(walk(self.root))
        self.node = {tuple(c["path"]): c for c in self.cmds}
        self.args = [(c, a) for c in self.cmds for a in c["args"]]
        self.leaves = [c for c in self.cmds if not c["commands"] and c["path"]]
        self.leaves = [c for c in self.leaves if c["path"][-1] != "help"]
        self.retired = {r["old"] for r in dump.get("retirements", [])}
        ex = dump["extractor"]
        self.repeats_root = "global" not in ex["recovered_fields"] and self.kind not in PARSER_KINDS
        self.root_flags = {a["long"]: self.spec(a) for a in self.root["args"] if a.get("long")}
        self.collapsed = 0
        self.shown: dict[str, int] = {}

    @staticmethod
    def spec(arg: dict) -> str:
        return json.dumps({k: v for k, v in arg.items() if k != "provenance"}, sort_keys=True)

    def table(self, name: str):
        return self.vocab[name] if self.vocab else {}

    def visible(self, cmd: dict) -> dict[str, dict]:
        """Long flags usable on cmd: its own and the global ones of its ancestors."""
        out = {}
        for size in range(len(cmd["path"])):
            for a in self.node[tuple(cmd["path"][:size])]["args"]:
                if a.get("long") and a.get("global"):
                    out[a["long"]] = a
        out.update({a["long"]: a for a in cmd["args"] if a.get("long")})
        return out

    def hit(self, rule: str, message: str, cmd: dict | None = None, arg: dict | None = None):
        # shortcut: a help walk repeats every root flag in each subcommand's help; one report
        # at the root stands for all repeats. Upgrade: none needed once a parser model supplies global.
        root_spec = self.root_flags.get(arg.get("long")) if arg and cmd and cmd["path"] else None
        if self.repeats_root and root_spec and root_spec == self.spec(arg):
            self.collapsed += 1
            return
        command = " ".join(cmd["path"]) if cmd else ""
        flag = label(arg) if arg else None
        if rule in INFO_RULES or not self.family:
            where = " ".join(p for p in (self.tool, command, flag) if p)
            tail = "" if self.family else " (foreign tool)"
            self.report.checked(rule)
            self.shown[rule] = self.shown.get(rule, 0) + 1
            if self.shown[rule] <= INFO_CAP:
                self.report.note("info", f"{where}: {message}{tail}", rule=rule, path=self.path)
            return
        severity = "must" if rule in MUST_RULES else "should"
        self.report.finding(
            self.path, rule, severity, message, tool=self.tool, command=command, flag=flag
        )


RULES: list[tuple] = []
CROSS: list[tuple] = []


def rule(rule_id: str, *fields: str, registry: bool = False):
    def deco(fn):
        RULES.append((rule_id, fields, registry, fn))
        return fn

    return deco


def cross(rule_id: str):
    def deco(fn):
        CROSS.append((rule_id, fn))
        return fn

    return deco


def type_gap(x: Ctx) -> str:
    """Why the dump's value_type cannot be read, or empty; a registry-mapped help walk counts as read."""
    why = lacks(x, ("value_type",), False)
    return "" if why and any("value_type" in a for _, a in x.args) else why


def lacks(x: Ctx, fields: tuple, registry: bool) -> str:
    """The input a rule misses on this dump, or an empty string."""
    if registry and x.vocab is None:
        return "registry"
    ex = x.dump["extractor"]
    for f in fields:
        if f in ex["recovered_fields"] or (x.kind in PARSER_KINDS and f not in ex["lost_fields"]):
            continue
        return f"field {f} " + ("lost" if f in ex["lost_fields"] else "not looked at")
    return ""


# --- value grammar ---------------------------------------------------------------------------


@rule("ARGS-VAL-01", "value_type", "arity")
def val01(x: Ctx):
    for c, a in x.args:
        if not is_switch(a):
            continue
        if a.get("arity", {}).get("max", 0) > 0:
            x.hit("ARGS-VAL-01", "switch takes values; declare it value-less", c, a)
        elif a.get("value_type", "bool") not in ("bool", "count"):
            x.hit("ARGS-VAL-01", f"switch has value type {a['value_type']}; expected bool", c, a)


def pairs(cmd: dict):
    """Yield (negative, positive) long-flag pairs on one command."""
    by = {a["long"]: a for a in cmd["args"] if a.get("long")}
    for lg, neg in by.items():
        if lg.startswith("--no-") and "--" + lg[5:] in by:
            yield neg, by["--" + lg[5:]]


@rule("ARGS-VAL-02", "overrides")
def val02(x: Ctx):
    for c in x.cmds:
        for neg, pos in pairs(c):
            if not (is_switch(neg) and is_switch(pos)):
                continue
            both = pos["id"] in neg.get("overrides", []) and neg["id"] in pos.get("overrides", [])
            if not both:
                msg = f"{neg['long']} and {pos['long']} do not override each other in both ways"
                x.hit("ARGS-VAL-02", msg, c, neg)


@rule("ARGS-VAL-03")
def val03(x: Ctx):
    for c in x.cmds:
        longs = {a["long"]: a for a in c["args"] if a.get("long")}
        for lg, a in longs.items():
            m = RENAMED_NEGATION.match(lg)
            pos = longs.get("--" + m.group(1)) if m else None
            if pos is not None and is_switch(a) and is_switch(pos):
                x.hit(
                    "ARGS-VAL-03", f"{lg} negates {pos['long']}; spell it --no-{m.group(1)}", c, a
                )
            standalone = m and pos is None and lg.startswith(("--disable-", "--without-"))
            if standalone and is_switch(a):
                x.hit("ARGS-VAL-03", f"{lg} negates a feature; negate with --no-{m.group(1)}", c, a)
            if lg.startswith("--no-") and a.get("value_name"):
                x.hit("ARGS-VAL-03", f"{lg} takes a value; a --no-X flag is a switch", c, a)


@rule("ARGS-VAL-04")
def val04(x: Ctx):
    allowed = x.table("orphans_allow") or []
    for c in x.cmds:
        seen = x.visible(c)
        for a in c["args"]:
            lg = a.get("long", "")
            if lg.startswith("--no-") and "--" + lg[5:] not in seen and lg not in allowed:
                x.hit("ARGS-VAL-04", f"{lg} has no --{lg[5:]} on this command", c, a)


@rule("ARGS-VAL-05")
def val05(x: Ctx):
    for parent in x.cmds:
        kids = parent["commands"]
        negs = {
            a["long"][5:]: k
            for k in kids
            for a in k["args"]
            if a.get("long", "").startswith("--no-")
        }
        for k in kids:
            have = {a.get("long") for a in k["args"]}
            for name, owner in negs.items():
                if f"--{name}" in have and f"--no-{name}" not in have:
                    msg = f"--no-{name} exists on {' '.join(owner['path'])} but not here"
                    x.hit(
                        "ARGS-VAL-05",
                        msg,
                        k,
                        next(a for a in k["args"] if a.get("long") == f"--{name}"),
                    )


@rule("ARGS-VAL-06", "default_values")
def val06(x: Ctx):
    if x.kind not in PARSER_KINDS:
        raise Skip("field default_values lost")
    for c in x.cmds:
        if not c["path"] or c["path"][-1] not in ("set", "update", "edit", "config"):
            continue
        for neg, pos in pairs(c):
            if neg.get("default_values") or pos.get("default_values"):
                x.hit(
                    "ARGS-VAL-06",
                    f"{pos['long']} pair has a default; absent must mean unchanged",
                    c,
                    pos,
                )


@rule("ARGS-VAL-08", "help")
def val08(x: Ctx):
    for c in x.cmds:
        for neg, pos in pairs(c):
            texts = [pos.get("help"), neg.get("help")]
            if texts == [None, None]:
                continue
            texts = [t or "" for t in texts]
            if texts[0] == texts[1]:
                count = len(DEFAULT_MARK.findall(texts[0]))
            else:
                count = sum(len(DEFAULT_MARK.findall(t)) for t in texts)
                if all(re.search(r"unchanged|inherit", t.lower()) for t in texts):
                    count = 1
            if count != 1:
                msg = f"{pos['long']} pair states {count} default markers; expected exactly 1"
                x.hit("ARGS-VAL-08", msg, c, pos)


@rule("ARGS-VAL-10", "value_optional", "equals_required")
def val10(x: Ctx):
    for c, a in x.args:
        if a.get("value_optional") and not a.get("equals_required"):
            x.hit("ARGS-VAL-10", "optional value without require-equals; attach it with =", c, a)


@rule("ARGS-VAL-12", "arity")
def val12(x: Ctx):
    for c, a in x.args:
        ar = a.get("arity")
        if ar and is_flag(a) and ar.get("max", 2) > 1 and ar["min"] != ar.get("max"):
            msg = f"arity {ar['min']}..{ar.get('max', 'unbounded')}; one value per occurrence"
            x.hit("ARGS-VAL-12", msg, c, a)


@rule("ARGS-VAL-13", "delimiter", "repeatable")
def val13(x: Ctx):
    for c, a in x.args:
        if a.get("delimiter") and not a.get("repeatable"):
            x.hit("ARGS-VAL-13", "splits on a delimiter but is not repeatable", c, a)


@rule("ARGS-VAL-14", "delimiter", "value_type")
def val14(x: Ctx):
    for c, a in x.args:
        if a.get("delimiter") != ",":
            continue
        kind = a.get("value_type")
        if kind in ("path", "glob", "regex", "url", "key_value"):
            x.hit("ARGS-VAL-14", f"splits on , but a {kind} value can contain a comma", c, a)
        elif kind == "string":
            where = " ".join([x.tool, *c["path"], label(a)])
            x.report.note("unverified", f"{where}: string flag splits on ,", rule="ARGS-VAL-14")


@rule("ARGS-VAL-17", "choices")
def val17(x: Ctx):
    skipped, seps, first_underscore = 0, set(), None
    for c, a in x.args:
        if a.get("provenance", {}).get("choices") == "heuristic":
            skipped += 1
            continue
        for v in a.get("choices", []):
            if not CHOICE_RE.match(v):
                x.hit("ARGS-VAL-17", f"choice {v!r} is not lowercase with one separator", c, a)
            seps |= {s for s in "-_" if s in v}
            if "_" in v and first_underscore is None:
                first_underscore = (c, a)
    if seps == {"-", "_"} and first_underscore:
        x.hit("ARGS-VAL-17", "choice values mix - and _ in one tool", *first_underscore)
    if skipped:
        msg = f"{x.tool}: {skipped} choice lists with heuristic provenance skipped"
        x.report.note("info", msg, rule="ARGS-VAL-17", path=x.path)


@rule("ARGS-VAL-18")
def val18(x: Ctx):
    for c, a in x.args:
        long = a.get("long", "")
        if (
            long
            and (long in TIME_FLAGS or long[2:].endswith(TIME_TAILS))
            and a.get("value_type")
            in (
                "int",
                "float",
            )
        ):
            x.hit("ARGS-VAL-18", f"{long} takes a unitless number; take <DURATION>", c, a)
        if a.get("long") and UNIT_SUFFIX.search(a["long"]):
            x.hit(
                "ARGS-VAL-18", "unit in the flag name; take a <DURATION> with a unit suffix", c, a
            )
        elif a.get("value_name", "").upper() in UNIT_NAMES:
            x.hit("ARGS-VAL-18", f"value name {a['value_name']} names a unit; use DURATION", c, a)
    if why := type_gap(x):
        raise Partial(f"{why}; the name half ran")


@rule("ARGS-VAL-19", "help", "default_values")
def val19(x: Ctx):
    for c, a in x.args:
        text = a.get("help", "")
        has_default = DEFAULT_MARK.search(text) or a.get("default_values")
        bounded = a.get("value_name") and not a.get("choices") and BOUND_WORDS.search(text)
        if bounded and not has_default:
            x.hit("ARGS-VAL-19", "help names a bound and shows no default", c, a)


@rule("ARGS-VAL-20", "value_name", "repeatable")
def val20(x: Ctx):
    for c, a in x.args:
        if a.get("repeatable") and is_flag(a) and plural(a.get("value_name", "")):
            x.hit(
                "ARGS-VAL-20",
                f"list flag value name {a['value_name']} is plural; use singular",
                c,
                a,
            )


@rule("ARGS-VAL-23", "hyphen_values_allowed")
def val23(x: Ctx):
    for c in x.cmds:
        loose = [a for a in c["args"] if a.get("hyphen_values_allowed")]
        for a in loose:
            if a.get("value_type") == "int":
                x.hit("ARGS-VAL-23", "int flag accepts hyphen-leading values", c, a)
        if len(loose) > 1:
            x.hit("ARGS-VAL-23", f"{len(loose)} args accept hyphen-leading values", c, loose[1])
    if why := type_gap(x):
        raise Partial(f"{why}; the count half ran")


# --- command shape ---------------------------------------------------------------------------


@rule("ARGS-CMD-01")
def cmd01(x: Ctx):
    pair_rows = x.table("operand_pair") or []
    for c in x.cmds:
        ops = operands(c)
        kinds = {("*" if a.get("repeatable") else a["id"]) for a in ops}
        command, names = " ".join(c["path"]), {operand_name(a) for a in ops}
        rows = [r for r in pair_rows if (r["tool"], r["command"]) == (x.tool, command)]
        named = [
            r for r in rows if r["category"] in OPERAND_CATEGORIES and set(r["operands"]) == names
        ]
        if len(kinds) > 1 and not named:
            x.hit(
                "ARGS-CMD-01",
                f"{len(kinds)} operand kinds; keep one and pass the rest as flags",
                c,
                ops[1],
            )
        for r in rows:
            if r["category"] == "subject_placement" and len(ops) > 1 and ops[1].get("required"):
                x.hit(
                    "ARGS-CMD-01",
                    "second operand of a subject_placement pair is required",
                    c,
                    ops[1],
                )


def concept_of(x: Ctx, name: str) -> str:
    def norm(text: str) -> str:
        text = re.sub(r"[-_]", "", text.lower())
        return text.removesuffix("s")

    mapped = {norm(n): row["key"] for row in x.table("concept") or [] for n in row["names"]}
    return mapped.get(norm(name), norm(name))


@rule("ARGS-CMD-02")
def cmd02(x: Ctx):
    as_operand: dict[str, set] = {}
    for c in x.cmds:
        for a in operands(c):
            key = concept_of(x, operand_name(a))
            as_operand.setdefault(key, set()).add(tuple(c["path"]))
            if key.startswith(("dest.", "ctx.")):
                x.hit("ARGS-CMD-02", f"{key} concept passed as an operand; use a flag", c, a)
    clash: dict[str, list] = {}
    for c, a in x.args:
        if a.get("long") and a.get("value_name"):
            where = as_operand.get(concept_of(x, a["long"].lstrip("-")), set())
            if where - {tuple(c["path"])}:
                clash.setdefault(a["long"], []).append((c, a))
    for long, hits in clash.items():  # one finding per flag name, not per command
        c, a = min(hits, key=lambda h: h[0]["path"])
        x.hit("ARGS-CMD-02", f"{long} is an operand on another command (on {plural_n(hits)})", c, a)


@rule("ARGS-CMD-03", "value_name", "position", "repeatable")
def cmd03(x: Ctx):
    lost = set(x.dump["extractor"]["lost_fields"])
    groups: dict[str, dict] = {}
    for c in x.cmds:
        for a in operands(c):
            name = operand_name(a)
            spec = (name, a.get("position"), a.get("required"), a.get("repeatable"))
            first = groups.setdefault(concept_of(x, name), {}).setdefault(spec, (c, a))
            if len(groups[concept_of(x, name)]) == 2 and first == (c, a):
                x.hit(
                    "ARGS-CMD-03",
                    f"operand {name} differs in name, position, required or repeat",
                    c,
                    a,
                )
            if name.upper() in GENERIC_OPERANDS:
                x.hit("ARGS-CMD-03", f"operand name {name} is generic; name its role", c, a)
            if "repeatable" in lost or name.upper() in PASSTHROUGH_NAMES:
                continue
            if bool(a.get("repeatable")) and not plural(name):
                x.hit("ARGS-CMD-03", f"operand {name} is repeatable; name it in the plural", c, a)
            elif plural(name) and not a.get("repeatable"):
                x.hit(
                    "ARGS-CMD-03", f"operand {name} takes one value; name it in the singular", c, a
                )


@rule("ARGS-CMD-04", "required")
def cmd04(x: Ctx):
    for c in x.cmds:
        ops = operands(c)
        if any(a.get("required") for a in ops) or sum(bool(a.get("repeatable")) for a in ops) > 1:
            continue
        for a in c["args"]:
            if a.get("required") and a.get("long", "")[2:] in REQUIRED_FLAG_NAMES:
                x.hit(
                    "ARGS-CMD-04",
                    f"{a['long']} is required and the command has no subject operand",
                    c,
                    a,
                )


@rule("ARGS-CMD-05", "conflicts", "help")
def cmd05(x: Ctx):
    relation = re.compile(r"cannot be (?:used|combined) with|mutually exclusive", re.IGNORECASE)
    for c, a in x.args:
        if relation.search(a.get("help", "")) and not a.get("conflicts"):
            x.hit("ARGS-CMD-05", "help states a conflict the parser does not declare", c, a)


@rule("ARGS-CMD-06", registry=True)
def cmd06(x: Ctx):
    verbs = x.table("verbs")
    forbidden = {w: v for v, row in verbs.items() for w in row.get("forbidden", [])}
    skip = set(x.row.get("local_verbs", [])) | set(x.table("noun_leaves"))
    unlisted = []
    for c in x.leaves:
        name = c["path"][-1]
        if name in verbs or name in skip:
            continue
        if name in forbidden:
            x.hit("ARGS-CMD-06", f"{name} is a forbidden synonym of {forbidden[name]}", c)
        else:
            unlisted.append(name)
    if unlisted:
        msg = (
            f"{x.tool}: {len(unlisted)} leaves outside the verb registry: {', '.join(unlisted[:8])}"
        )
        x.report.note("info", msg, rule="ARGS-CMD-06", path=x.path)


def first_word(text: str) -> str:
    words = text.split()
    return words[0].lower().strip(".,:;()`\"'") if words else ""


@rule("ARGS-CMD-09", "summary", registry=True)
def cmd09(x: Ctx):
    verbs, nouns = x.table("verbs"), set(x.table("noun_leaves"))
    spellings = {
        v: {v, *row.get("gloss", []), *row.get("forbidden", [])} for v, row in verbs.items()
    }
    others = {v: set().union(*(w for k, w in spellings.items() if k != v)) for v in verbs}
    for c in x.leaves:
        name = c["path"][-1]
        if name not in verbs or name in nouns or not c.get("summary"):
            continue
        word = first_word(c["summary"])
        stems = {word, word.removesuffix("s"), word.removesuffix("es")}
        if stems & ({name} | set(verbs[name].get("gloss", []))):
            continue
        if stems & others.get(name, set()):  # another registered verb: an English gloss is not one
            x.hit("ARGS-CMD-09", f"summary opens with {word!r}; expected {name} or its gloss", c)


@rule("ARGS-CMD-10", registry=True)
def cmd10(x: Ctx):
    verbs, limits = x.table("verbs"), x.table("limits")
    for c in x.cmds:
        if not c["path"]:
            continue
        name = c["path"][-1]
        if c["commands"] and name in verbs:
            x.hit("ARGS-CMD-10", f"group {name} is named after a verb; name groups with nouns", c)
        if c["commands"] and name.endswith("s") and name not in x.table("plural_ok"):
            x.hit("ARGS-CMD-10", f"group {name} is plural; use the singular", c)
        if "depth" in limits and len(c["path"]) > limits["depth"]:
            x.hit("ARGS-CMD-10", f"path is {len(c['path'])} words deep; limit {limits['depth']}", c)


@rule("ARGS-CMD-11", registry=True)
def cmd11(x: Ctx):
    top, limit = x.root["commands"], x.table("limits").get("top_level")
    if limit and len(top) > limit:
        x.hit("ARGS-CMD-11", f"{len(top)} top-level commands; the limit is {limit}", x.root)
    if any(c["commands"] for c in top):
        local = set(x.row.get("local_verbs", []))
        for c in top:
            if (
                not c["commands"]
                and re.fullmatch(r"[a-z]+-[a-z]+", c["path"][-1])
                and c["path"][-1] not in local
            ):
                x.hit("ARGS-CMD-11", f"flat leaf {c['path'][-1]} beside command groups", c)


@rule("ARGS-CMD-12", "value_name", registry=True)
def cmd12(x: Ctx):
    verbs = x.table("verbs")
    for c in x.leaves:
        name = c["path"][-1]
        inverse = verbs.get(name, {}).get("inverse")
        if not inverse:
            continue
        twin = x.node.get((*c["path"][:-1], inverse))
        if twin is None:
            x.hit("ARGS-CMD-12", f"no sibling {inverse} for {name}", c)
            continue
        mine, theirs = ([operand_name(a) for a in operands(n)] for n in (c, twin))
        short, longer = min(mine, theirs, key=len), max(mine, theirs, key=len)
        if longer[: len(short)] != short:
            x.hit(
                "ARGS-CMD-12", f"operands of {name} and {inverse} are not a prefix of each other", c
            )


@rule("ARGS-CMD-13", "aliases", registry=True)
def cmd13(x: Ctx):
    allowed, by_name = x.table("aliases"), {}
    for c in x.cmds:
        if not c["path"]:
            continue
        names = [a["name"] for a in c.get("aliases", [])]
        if len(names) > 1:
            x.hit("ARGS-CMD-13", f"{len(names)} aliases; at most one", c)
        for a in c.get("aliases", []):
            if a["name"] not in allowed:
                x.hit("ARGS-CMD-13", f"alias {a['name']} is not in the registry", c)
            elif allowed[a["name"]] != c["path"][-1]:
                x.hit("ARGS-CMD-13", f"alias {a['name']} belongs to {allowed[a['name']]}", c)
            old = " ".join([*c["path"][:-1], a["name"]])
            if a.get("hidden") and old not in x.retired and a["name"] not in x.retired:
                x.hit("ARGS-CMD-13", f"hidden alias {a['name']} has no retirements row", c)
        if not c["commands"]:
            by_name.setdefault(c["path"][-1], []).append((c, set(names)))
    for name, group in by_name.items():
        union = set().union(*(s for _, s in group))
        for c, s in group:
            if s != union:
                x.hit("ARGS-CMD-13", f"leaf {name} lacks alias {min(union - s)} of its twin", c)


@rule("ARGS-CMD-16")
def cmd16(x: Ctx):
    by_name: dict[str, list] = {}
    for c in x.leaves:
        by_name.setdefault(c["path"][-1], []).append(c)
    for group in by_name.values():
        if len({tuple(c["path"][:-1]) for c in group}) < 2:
            continue
        seen: dict[str, tuple] = {}
        for c in group:
            for a in c["args"]:
                if not a.get("long"):
                    continue
                spec = json.dumps([a.get(f) for f in PAIR_FIELDS], default=str)
                if seen.setdefault(a["long"], (spec, c))[0] != spec:
                    msg = f"{a['long']} differs from the same flag on {' '.join(seen[a['long']][1]['path'])}"
                    x.hit("ARGS-CMD-16", msg, c, a)


@rule("ARGS-CMD-20", "conflicts")
def cmd20(x: Ctx):
    for c in x.cmds:
        by = {a["long"]: a for a in c["args"] if a.get("long")}
        if "--check" in by:
            for f in ("--fix", "--write"):
                if f in by and by["--check"]["id"] not in by[f].get("conflicts", []):
                    x.hit("ARGS-CMD-20", f"{f} does not conflict with --check", c, by[f])


# --- evolution -------------------------------------------------------------------------------


def old_names(c: dict, a: dict | None) -> set[str]:
    command = " ".join(c["path"])
    if a is None:
        return {command}
    spelled = [s for s in (a.get("long"), a.get("short")) if s]
    return set(spelled) | {f"{command} {s}".strip() for s in spelled}


def spellings(x: Ctx):
    """Yield (command, arg or None, node) for every command below the root and every arg."""
    for c in x.cmds:
        if c["path"]:
            yield c, None, c
        for a in c["args"]:
            yield c, a, a


@rule("ARGS-EVO-07", "hidden", "deprecated")
def evo07(x: Ctx):
    for c, a, node in spellings(x):
        if (node.get("hidden") or node.get("deprecated")) and not old_names(c, a) & x.retired:
            what = "hidden" if node.get("hidden") else "deprecated"
            x.hit("ARGS-EVO-07", f"{what} spelling has no retirements row", c, a)


@rule("ARGS-EVO-13", "deprecated", "hidden")
def evo13(x: Ctx):
    for c, a, node in spellings(x):
        if node.get("deprecated") and not node.get("hidden"):
            x.hit("ARGS-EVO-13", "deprecated spelling is still listed in help", c, a)


@rule("ARGS-EVO-15", "stability")
def evo15(x: Ctx):
    for c, a, node in spellings(x):
        text = node.get("help" if a else "summary", "")
        if node.get("stability") == "experimental" and not text.lower().startswith(
            "(experimental)"
        ):
            x.hit("ARGS-EVO-15", "experimental surface does not open with (experimental)", c, a)


@rule("JDOC-SHAPE-04", "output_mode")
def shape04(x: Ctx):
    for c in x.leaves or [x.root]:
        if "output_mode" not in c:
            x.hit("JDOC-SHAPE-04", "leaf command declares no output mode", c)


# --- flag, env and config seam ---------------------------------------------------------------


def env_pairs(x: Ctx) -> list[tuple]:
    """(env name, arg, command) for every env var linked to a flag."""
    out, seen = [], set()
    longs = {a["long"]: (c, a) for c, a in reversed(x.args) if a.get("long")}
    for c, a in x.args:
        if a.get("env"):
            out.append((a["env"], a, c))
            seen.add((a["env"], a.get("long")))
    for e in x.dump.get("env_vars", []):
        if e.get("flag") in longs and (e["name"], e["flag"]) not in seen:
            c, a = longs[e["flag"]]
            out.append((e["name"], a, c))
    return out


def expected_env(prefix: str, a: dict) -> str:
    stem = a.get("config_key") or a["long"][2:]
    return f"{prefix}_{re.sub(r'[-.]', '_', stem).upper()}"


@rule("SEAM-01", "env", registry=True)
def seam01(x: Ctx):
    prefix = x.row.get("env_prefix")
    if not prefix:
        raise Skip("registry")
    foreign, excused = (
        x.table("foreign_env"),
        {(r["tool"], r["env"]) for r in x.table("env_exception")},
    )
    pairs_ = env_pairs(x)
    linked = {name for name, _, _ in pairs_}
    for name, a, c in pairs_:
        want = expected_env(prefix, a) if a.get("long") else name
        if name != want and (x.tool, name) not in excused:
            x.hit("SEAM-01", f"{name} backs {label(a)}; expected {want}", c, a)
    known = linked | {e["name"] for e in x.dump.get("env_vars", [])}
    for name in sorted(known):
        if not name.startswith(prefix + "_") and not glob_match(name, foreign):
            x.hit("SEAM-01", f"{name} lacks the {prefix}_ prefix", x.root)
    flags = {expected_env(prefix, a): a for _, a in x.args if a.get("long")}
    for e in x.dump.get("env_vars", []):
        derived = flags.get(e["name"], {})
        if (
            e["name"] not in linked
            and derived
            and "flag" not in e
            and e["name"] not in derived.get("help", "")
        ):
            x.hit(
                "SEAM-01",
                f"{e['name']} is the derived name of {derived['long']} but is not linked",
                x.root,
            )
    for r in x.table("env_exception"):
        if r["tool"] == x.tool and r["env"] not in linked:
            x.hit("SEAM-01", f"env_exception {r['env']} matches no flag and env pair", x.root)


@rule("SEAM-02", "env", registry=True)
def seam02(x: Ctx):
    prefix = x.row.get("env_prefix")
    if not prefix:
        raise Skip("registry")
    per_flag: dict[str, list] = {}
    for name, a, c in env_pairs(x):
        if a.get("long") and name != expected_env(prefix, a):
            owner = next(
                (b for _, b in x.args if b.get("long") and expected_env(prefix, b) == name), None
            )
            if owner is not None and owner["long"] != a["long"]:
                x.hit("SEAM-02", f"{name} derives from {owner['long']} but backs {a['long']}", c, a)
        per_flag.setdefault(a.get("long", ""), []).append((name.replace("DEFAULT_", "", 1), a, c))
    for items in per_flag.values():
        names = [n for n, _, _ in items]
        if len(names) > len(set(names)):
            x.hit("SEAM-02", f"two env vars back {label(items[0][1])}", items[0][2], items[0][1])


@rule("SEAM-16", "help", "env")
def seam16(x: Ctx):
    prefix = x.row.get("env_prefix") or x.tool.upper()
    known = {e["name"] for e in x.dump.get("env_vars", [])} | {
        a["env"] for _, a in x.args if a.get("env")
    }
    has_key = not lacks(x, ("config_key",), False)
    for c, a in x.args:
        text = a.get("help", "")
        if a.get("env") and f"[env: {a['env']}" not in text:
            x.hit("SEAM-16", f"help lacks [env: {a['env']}]", c, a)
        if has_key and a.get("config_key") and f"[config: {a['config_key']}]" not in text:
            x.hit("SEAM-16", f"help lacks [config: {a['config_key']}]", c, a)
        for token in sorted(set(re.findall(rf"\b{re.escape(prefix)}_[A-Z0-9_]+\b", text))):
            if token not in known:
                x.hit("SEAM-16", f"help names {token}, which no flag or env_vars row backs", c, a)
    if not has_key:
        raise Partial(f"{lacks(x, ('config_key',), False)}; the [env:] half ran")


@rule("SEAM-20", "global", "choices")
def seam20(x: Ctx):
    for c, a in x.args:
        at_root = not c["path"] and a.get("global")
        if a.get("long") == "--format" and not at_root:
            x.hit("SEAM-20", "--format is defined here; define it once at the root as global", c, a)
        if a.get("long") == "--json" and c["path"]:
            x.hit("SEAM-20", "per-command --json; use the global --format json", c, a)
        offers_json = "json" in [v.lower() for v in a.get("choices", [])]
        if offers_json and a.get("long") not in ("--format", "--progress", "--message-format"):
            x.hit("SEAM-20", f"{label(a)} offers json; only --format selects JSON", c, a)


@rule("SEAM-21", "choices")
def seam21(x: Ctx):
    found = [(c, a) for c, a in x.args if a.get("long") == "--format"]
    if not found:
        msg = f"{x.tool} has no --format"
        x.report.note("absent", msg, rule="SEAM-21", path=x.path)
        return
    c, a = found[0]
    if set(a.get("choices", [])) != {"plain", "json"}:
        x.hit(
            "SEAM-21", f"--format choices are {a.get('choices', [])}; expected plain and json", c, a
        )


@rule("SEAM-22", "choices", "value_type")
def seam22(x: Ctx):
    for c, a in x.args:
        if a.get("long") == "--output" or a.get("short") == "-o":
            if a.get("choices"):
                x.hit("SEAM-22", "output takes a destination path, not a format", c, a)
            elif a.get("value_type", "path") != "path":
                x.hit("SEAM-22", f"output has value type {a['value_type']}; expected path", c, a)
        if a.get("long") == "--json" and a.get("value_name"):
            x.hit("SEAM-22", "--json takes a value; make it a switch", c, a)


@rule("SEAM-24")
def seam24(x: Ctx):
    for c, a in x.args:
        if a.get("long") in QUERY_FLAGS:
            x.hit("SEAM-24", f"{a['long']} embeds a query language; offer a bounded --fields", c, a)


# --- family vocabulary -----------------------------------------------------------------------


@rule("FAM-VOC-03", registry=True)
def voc03(x: Ctx):
    banned = {w for row in x.table("flag") for w in row.get("forbid", [])}
    for c, a in x.args:
        for spelling in [a.get("long"), *[al["name"] for al in a.get("aliases", [])]]:
            if spelling in banned:
                x.hit("FAM-VOC-03", f"{spelling} is a registered forbidden synonym", c, a)


@rule("FAM-VOC-04b", registry=True)
def voc04b(x: Ctx):
    shorts = x.table("short")
    missing: dict[str, list] = {}
    for c, a in x.args:
        if not a.get("short"):
            continue
        rows = [r for r in shorts if r["letter"] == a["short"][1:]]
        if any(r["policy"] == "reserved" for r in rows):
            x.hit("FAM-VOC-04b", f"{a['short']} is a reserved letter", c, a)
            continue
        ok = any(
            r.get("long") == a.get("long") and (r["policy"] != "local" or r["tool"] == x.tool)
            for r in rows
        )
        if not ok:
            missing.setdefault(a["short"], []).append((c, a))
    for letter, hits in missing.items():  # one finding per letter, not per command
        c, a = min(hits, key=lambda h: h[0]["path"])
        what = a.get("long", "a short-only flag")
        x.hit("FAM-VOC-04b", f"{letter} has no short row for {what} (on {plural_n(hits)})", c, a)


@rule("FAM-VOC-05")
def voc05(x: Ctx):
    for c, a in x.args:
        if a.get("short") == "-v" and not (is_switch(a) and a.get("long") == "--verbose"):
            x.hit("FAM-VOC-05", "-v is not a switch with long --verbose", c, a)


@rule("FAM-VOC-06")
def voc06(x: Ctx):
    for c, a in x.args:
        if a.get("long") == "--force" and a.get("short"):
            x.hit("FAM-VOC-06", f"--force has the short {a['short']}; spell it out", c, a)


@rule("FAM-VOC-09", "help")
def voc09(x: Ctx):
    for c, a in x.args:
        text = a.get("help", "").lower()
        if a.get("long") == "--frozen" and not ("locked" in text and "offline" in text):
            x.hit("FAM-VOC-09", "--frozen help does not mention both locked and offline", c, a)


@rule("FAM-VOC-22")
def voc22(x: Ctx):
    for c, a in x.args:
        if a.get("long") in ("--cwd", "--chdir", "--working-dir"):
            x.hit("FAM-VOC-22", f"{a['long']} is not the family spelling; use --directory", c, a)
        if a.get("short") == "-C" and a.get("long") != "--directory":
            x.hit("FAM-VOC-22", "-C is bound to something other than --directory", c, a)


@rule("FAM-VOC-23")
def voc23(x: Ctx):
    for c in x.cmds:
        seen = x.visible(c)
        if "--yes" in seen and "--no-input" not in seen:
            x.hit("FAM-VOC-23", "--yes without --no-input", c, seen["--yes"])


@rule("FAM-VOC-24")
def voc24(x: Ctx):
    for c, a in x.args:
        if a.get("long") == "--limit" and a.get("value_type", "int") != "int":
            x.hit("FAM-VOC-24", f"--limit has value type {a['value_type']}; expected int", c, a)
        if a.get("long") == "--profile":
            x.hit("FAM-VOC-24", "--profile has no family meaning; record a decision", c, a)
    if why := type_gap(x):
        raise Partial(f"{why}; the --profile half ran")


@rule("FAM-VOC-26")
def voc26(x: Ctx):
    for c, a in x.args:
        if a.get("long") == "--dry-run" and a.get("value_name"):
            x.hit("FAM-VOC-26", "--dry-run takes a value; keep it a switch", c, a)


def groups(ctxs: list[Ctx]) -> dict[str, list[Ctx]]:
    """Family tools compare with each other; a foreign tool compares with itself."""
    out: dict[str, list[Ctx]] = {}
    for x in ctxs:
        out.setdefault("" if x.family else x.tool, []).append(x)
    return out


def occurrences(members: list[Ctx]) -> dict[str, list[tuple]]:
    out: dict[str, list[tuple]] = {}
    for x in members:
        for c, a in x.args:
            if a.get("long"):
                out.setdefault(a["long"], []).append((x, c, a))
    return out


def norm_type(kind: str) -> str:
    return "bool" if kind == "count" else kind


def seen_type(x: Ctx, a: dict, want: str | None) -> str:
    """The arg's type; argparse has no path type without type=Path, so its string may be a path."""
    kind = norm_type(a["value_type"])
    return want if kind == "string" and want == "path" and x.kind == "argparse_ast" else kind


@cross("FAM-VOC-02")
def voc02(ctxs: list[Ctx], vocab: dict | None):
    registered = {r["name"]: r["type"] for r in vocab["flag"]} if vocab else {}
    for members in groups(ctxs).values():
        for lg, obs in occurrences(members).items():
            first_a = obs[0][2]
            want = registered.get(lg)
            first_kind = seen_type(obs[0][0], first_a, want) if first_a.get("value_type") else ""
            kinds = {seen_type(x, a, want) for x, _, a in obs if a.get("value_type")}
            if len(kinds) > 1:
                x, c, a = next(
                    (
                        o
                        for o in obs
                        if o[2].get("value_type") and seen_type(o[0], o[2], want) != first_kind
                    ),
                    obs[-1],
                )
                x.hit("FAM-VOC-02", f"{lg} has value types {sorted(kinds)}", c, a)
            for x, c, a in obs[1:]:
                if is_switch(a) != is_switch(first_a):
                    x.hit(
                        "FAM-VOC-02", f"{lg} is a switch in one place and valued in another", c, a
                    )
                    break
            done = set()
            for x, c, a in obs:
                if not want or want == "reserved" or x.tool in done:
                    continue
                bad_kind = a.get("value_type") and seen_type(x, a, want) != norm_type(want)
                if is_switch(a) != (norm_type(want) == "bool") or bad_kind:
                    done.add(x.tool)
                    x.hit("FAM-VOC-02", f"{lg} differs from its registered type {want}", c, a)


def first_sentence(a: dict) -> str:
    text = re.sub(r"\[[^\]]*\]", "", a.get("help", "")).strip()
    sentence = re.split(r"\.\s|\n", text)[0].rstrip(".").lower()
    if a.get("value_name"):
        sentence = sentence.replace(a["value_name"].lower(), "")
    return " ".join(sentence.split())


@cross("FAM-VOC-07")
def voc07(ctxs: list[Ctx], vocab: dict | None):
    for members in groups(ctxs).values():
        occ = occurrences(members)
        for lg in ("--config", "--project"):
            firsts: dict[str, tuple] = {}
            for x, c, a in occ.get(lg, []):
                firsts.setdefault(x.tool, (x, c, a))
                kind = seen_type(x, a, "path") if "value_type" in a else "path"
                if kind != "path" and firsts[x.tool][2] is a:
                    x.hit(
                        "FAM-VOC-07", f"{lg} has value type {a['value_type']}; expected path", c, a
                    )
            texts = {t: first_sentence(a) for t, (_, _, a) in firsts.items()}
            if len(set(texts.values())) > 1:
                base = next(iter(texts.values()))
                for tool, (x, c, a) in firsts.items():
                    if texts[tool] != base:
                        x.hit(
                            "FAM-VOC-07", f"{lg} help differs across tools: {texts[tool]!r}", c, a
                        )


@cross("FAM-VOC-12")
def voc12(ctxs: list[Ctx], vocab: dict | None):
    for members in groups(ctxs).values():
        for lg, obs in occurrences(members).items():
            names, done = {}, set()
            for x, c, a in obs:
                vn = a.get("value_name")
                if not vn:
                    continue
                names.setdefault(vn, (x, c, a))
                if vn.upper() in GENERIC_VALUE_NAMES and (x.tool, vn) not in done:
                    done.add((x.tool, vn))
                    x.hit("FAM-VOC-12", f"value name {vn} is generic; name the concept", c, a)
            for x, c, a in list(names.values())[1:]:
                x.hit("FAM-VOC-12", f"{lg} has value names {sorted(names)}", c, a)
                break


# --- registry, exemptions and dump shape -----------------------------------------------------


@rule("FAM-GATE-01", registry=True)
def gate01(x: Ctx):
    if x.row.get("owned") and x.kind in ("help", "help_completion"):
        x.hit(
            "FAM-GATE-01",
            "owned tool dumped from a help walk; export it from the parser model",
            x.root,
        )


@rule("FAM-GATE-25")
def gate25(x: Ctx):
    lost = set(x.dump["extractor"]["lost_fields"])
    for c, a in [(c, None) for c in x.cmds] + x.args:
        node = a or c
        for key in node:
            if key in lost:
                x.hit("FAM-GATE-25", f"field {key} is listed as lost but present", c, a)
            elif key not in RETIRE_PROVENANCE_SKIP and key not in node.get("provenance", {}):
                x.hit("FAM-GATE-25", f"field {key} has no provenance entry", c, a)


@rule("FAM-GATE-31", "value_type")
def gate31(x: Ctx):
    if x.kind not in ("help", "help_completion"):
        return
    for c, a in x.args:
        if "value_type" in a and a.get("provenance", {}).get("value_type") != "registry":
            x.hit("FAM-GATE-31", "help-walk value_type is not from the registry", c, a)


def registry_rules(report: Report, vocab: dict | None, path: str):
    ids = ("FAM-VOC-01", "FAM-VOC-25", "JDOC-NAME-02", "JDOC-SHAPE-05")
    if vocab is None:
        for r in ids:
            report.missing(r, "registry")
        return
    flags, shorts = vocab["flag"], vocab["short"]
    for r in ids:
        report.checked(r)

    def bad(rule_id: str, message: str, pointer: str):
        sev = "must" if rule_id in MUST_RULES else "should"
        report.finding(path, rule_id, sev, message, pointer=pointer)

    for i, f in enumerate(flags):
        has = any(
            s["policy"] in ("bound", "bound-weak") and s.get("long") == f["name"] for s in shorts
        )
        if f.get("short") and not has:
            bad(
                "FAM-VOC-01",
                f"{f['name']} has short {f['short']} and no bound short row",
                f"/flag/{i}",
            )
    names = {f["name"] for f in flags}
    for i, s in enumerate(shorts):
        if s["policy"] not in ("bound", "bound-weak"):
            continue
        if s["long"] not in names:
            bad(
                "FAM-VOC-01",
                f"short {s['letter']} names {s['long']}, which has no flag row",
                f"/short/{i}",
            )
        if s["letter"] not in "hVvqj" and not str(s.get("why", "")).strip():
            bad(
                "FAM-VOC-25",
                f"short {s['letter']} is outside the core set and has no why",
                f"/short/{i}",
            )
    missing = [k for k in ("key_case", "enum_case", "discriminator") if k not in vocab["json"]]
    if missing:
        bad("JDOC-NAME-02", f"[json] does not declare {', '.join(missing)}", "/json")
    undeclared = [t["name"] for t in vocab["tool"] if "presence" not in t]
    if "policy" not in vocab["json"]["presence"] and (undeclared or not vocab["tool"]):
        bad("JDOC-SHAPE-05", "[json.presence].policy is not declared", "/json/presence")


def gate06(report: Report, exemptions: Exemptions):
    if not exemptions.path:
        report.missing("FAM-GATE-06", "exemptions")
        return
    report.checked("FAM-GATE-06")
    counts: dict[tuple, int] = {}
    for row in exemptions.rows:
        if row["table"] == "exemption":
            key = (row["rule"], row["tool"])
            counts[key] = counts.get(key, 0) + 1
    pinned = {(r["rule"], r["tool"]) for r in exemptions.rows if r["table"] == "pin"}
    for (rule_id, tool), n in sorted(counts.items()):
        if n > 3 and (rule_id, tool) not in pinned:
            msg = f"{n} exemptions for {rule_id}; record one [[pin]] instead"
            report.finding(
                exemptions.path, "FAM-GATE-06", "should", msg, tool=tool, pointer=rule_id
            )


# --- command line ----------------------------------------------------------------------------


def lint(args: argparse.Namespace) -> int:
    fmt = output_format(args)
    vocab = load_vocabulary(args.vocabulary)
    exemptions = Exemptions(args.exemptions, args.today)
    if not args.dumps and vocab is None:
        raise Usage("no DUMP and no --vocabulary: nothing to check")
    report = Report(DECIDES)
    ctxs = []
    for path in args.dumps:
        dump = load_surface(path)
        report.fidelity.append(fidelity_line(dump))
        ctxs.append(Ctx(report, path, dump, vocab))
    gaps: dict[
        str, list[str]
    ] = {}  # rule -> why it did not run on a dump, even when it ran on others

    def gap(rule_id: str, x: Ctx, why: str) -> None:
        gaps.setdefault(rule_id, []).append(f"{why} in {x.tool}" if len(ctxs) > 1 else why)

    for rule_id, fields, registry, fn in RULES:
        if not ctxs:
            report.missing(rule_id, "surface")
        for x in ctxs:
            why = lacks(x, fields, registry)
            if why:
                gap(rule_id, x, why)
                continue
            try:
                fn(x)
            except Skip as err:
                gap(rule_id, x, str(err))
            else:
                report.checked(rule_id)
    for rule_id, fn in CROSS:
        if ctxs:
            fn(ctxs, vocab)
            report.checked(rule_id)
            for x in ctxs:
                if rule_id in TYPED_CROSS and (why := type_gap(x)):
                    gap(rule_id, x, f"{why}; the other halves ran")
        else:
            report.missing(rule_id, "surface")
    for rule_id, whys in gaps.items():  # a half-run rule is never listed under ran
        report.ran.discard(rule_id)
        report.missing(rule_id, "; ".join(whys))
    for x in ctxs:
        for rule_id, n in sorted(x.shown.items()):
            if n > INFO_CAP:
                msg = f"{x.tool}: {n - INFO_CAP} more hits not shown"
                report.note("info", msg, path=x.path, rule=rule_id)
        if x.collapsed:
            msg = (
                f"{x.tool}: {x.collapsed} hits on root flags repeated in subcommand help collapsed"
            )
            report.note("info", msg, path=x.path, rule="FAM-GATE-25")
    registry_rules(report, vocab, display_path(args.vocabulary) if args.vocabulary else "")
    gate06(report, exemptions)
    exemptions.apply(report, {x.tool for x in ctxs})
    return report.emit(fmt, args.must_only)


def self_test() -> int:
    base = materialize_fixtures("surface_lint")
    cases = sorted(base.glob("*/case.toml")) if base.is_dir() else []
    if not cases:
        raise Usage("no fixture directory found beside the script", "invalid_input")
    env = {
        "NO_COLOR": "1",
        "PATH": os.environ.get("PATH", ""),
        "SYSTEMROOT": os.environ.get("SYSTEMROOT", ""),
    }
    failed, names = 0, set()
    for case in cases:
        spec, folder = read_toml(case), case.parent
        names.add(folder.name)
        argv = [*spec["argv"], "--today", "2026-12-11"]
        if not spec.get("plain"):
            argv += ["--format", "json"]
        proc = subprocess.run(  # noqa: S603 - this interpreter running this script
            [sys.executable, "-I", str(pathlib.Path(__file__).resolve()), *argv],
            cwd=folder, env=env, stdin=subprocess.DEVNULL, capture_output=True, check=False,
        )  # fmt: skip
        out = proc.stdout.decode("utf-8", "replace")
        diffs = []
        if proc.returncode != spec["exit_code"]:
            diffs.append(f"exit {proc.returncode}, expected {spec['exit_code']}")
        elif spec["exit_code"] != 2 and spec.get("plain"):
            lines = out.splitlines()
            if not (lines[-2].startswith("ran: ") and lines[-1].startswith("did not run: ")):
                diffs.append("plain output does not end with ran and did not run")
            diffs += [f"missing {s!r}" for s in spec.get("stdout_contains", []) if s not in out]
        elif spec["exit_code"] != 2:
            doc = strict_loads(proc.stdout)
            notes = doc["notes"]
            got = {f["rule"] for f in doc["findings"]}
            ran = {n["rule"] for n in notes if n["type"] == "ran"}
            skipped = {n["rule"] for n in notes if n["type"] == "did_not_run"}
            diffs += [f"rules {sorted(got)}, expected {spec['rules']}"] * (
                got != set(spec["rules"])
            )
            diffs += [f"{r} not in ran" for r in spec.get("ran", []) if r not in ran]
            diffs += [f"{r} is in ran" for r in spec.get("not_ran", []) if r in ran]
            diffs += [
                f"{r} not in did not run" for r in spec.get("did_not_run", []) if r not in skipped
            ]
            diffs += [f"missing {s!r}" for s in spec.get("stdout_contains", []) if s not in out]
        if diffs:
            failed += 1
            print(f"FAIL {folder.name}: {'; '.join(diffs)}")
    uncovered = []
    for r in DECIDES:
        stem = r.lower()
        need = (
            (f"{stem}-info", f"{stem}-green")
            if r in INFO_RULES
            else (f"{stem}-red", f"{stem}-green")
        )
        if not all(n in names for n in need):
            uncovered.append(r)
    if uncovered:
        print(f"FAIL coverage: no red and green case for {', '.join(uncovered)}")
    covered = len(DECIDES) - len(uncovered)
    print(
        f"self-test: {len(cases) - failed} cases passed, {covered} of {len(DECIDES)} rules covered"
    )
    return EXIT_FINDINGS if failed or uncovered else EXIT_CLEAN


def main(argv: list[str]) -> int:
    parser = Parser(prog="surface_lint.py", description=__doc__.split("\n\n", 1)[0])
    add_common(parser)
    parser.add_argument("dumps", nargs="*", type=pathlib.Path, metavar="DUMP")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    return lint(args)


if __name__ == "__main__":
    sys.exit(run(main, sys.argv[1:], "surface_lint.py"))
