#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Compare two surface.json v1 dumps of one tool and red every unacknowledged change to its argument surface.

surface_diff.py --baseline DUMP [--ledger PATH] [--vocabulary PATH] [--format plain|json] [--must-only] CURRENT
surface_diff.py --self-test

Reads the release dump (baseline), the current dump and the optional ledger. Every change is
classified: G01-G13 for flags, operands and commands, R01-R03 for exit codes, D01 for a changed
help text. A BREAKING change stays red until a ledger row acknowledges it; a
SAFE change is counted and never reported. A field either dump lost is not comparable, and the rule
that needs it prints `did not run`, never green.

Decides: ARGS-EVO-01 to 05, 09, 10 (the tool version must rise with a break), 22 through codes
G01-G13 and R01-R03; FAM-GATE-16 (a stale ledger row), 17 (D01), 21 (KNOWN-MISSES.md beside the
baseline). The self-test covers FAM-GATE-22.

Does not decide: a change of meaning at an unchanged spelling (ARGS-EVO-06), hidden flags a help
walk never saw, and anything the dump lost. `--exemptions` is refused with exit 2: a break is
acknowledged only by a ledger row.

Fails on MUST and SHOULD findings; --must-only fails on MUST only.
Exit 0 clean, 1 findings, 2 usage error or broken input.
"""

from __future__ import annotations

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
    Parser,
    Report,
    Usage,
    add_common,
    display_path,
    family_tool,
    fidelity_line,
    ledger_gate,
    load_ledger,
    load_surface,
    load_vocabulary,
    materialize_fixtures,
    output_format,
    read_toml,
    refuse_exemptions,
    run,
    strict_loads,
)

DECIDES = (
    "ARGS-EVO-01",
    "ARGS-EVO-02",
    "ARGS-EVO-03",
    "ARGS-EVO-04",
    "ARGS-EVO-05",
    "ARGS-EVO-09",
    "ARGS-EVO-10",
    "ARGS-EVO-22",
    "FAM-GATE-16",
    "FAM-GATE-17",
    "FAM-GATE-21",
    "FAM-GATE-22",
)
SHOULD = frozenset({"ARGS-EVO-10", "ARGS-EVO-22", "FAM-GATE-17", "FAM-GATE-21", "FAM-GATE-22"})
# code -> (rule, verdict, fields both dumps must supply)
CODES = {
    "G01": ("ARGS-EVO-02", "BREAKING", ()),
    "G02": ("ARGS-EVO-02", "BREAKING", ()),
    "G03": ("ARGS-EVO-02", "BREAKING", ()),
    "G04": ("ARGS-EVO-04", "BREAKING", ("required",)),
    "G05": ("ARGS-EVO-01", "BREAKING", ("choices",)),
    "G06": ("ARGS-EVO-04", "BREAKING", ("value_type", "value_name")),
    "G07": ("ARGS-EVO-04", "BREAKING", ("arity", "passthrough")),
    "G08": ("ARGS-EVO-01", "BREAKING", ("global",)),
    "G09": ("ARGS-EVO-03", "BREAKING", ("default_values",)),
    "G10": ("ARGS-EVO-01", "WARN", ("requirements", "conflicts")),
    "G11": ("ARGS-EVO-01", "BREAKING", ("equals_required", "hyphen_values_allowed")),
    "G12": ("ARGS-EVO-01", "BREAKING", ("output_mode",)),
    "G13": ("ARGS-EVO-02", "BREAKING", ("env_vars",)),
    "R01": ("ARGS-EVO-01", "BREAKING", ("exit_codes",)),
    "R02": ("ARGS-EVO-01", "BREAKING", ("exit_codes",)),
    "R03": ("ARGS-EVO-01", "BREAKING", ("exit_codes",)),
    "D01": ("FAM-GATE-17", "DOC", ("help", "summary")),
}
HELP_KINDS = frozenset({"help", "help_completion"})
SEMVER = re.compile(r"^(\d+)\.(\d+)\.(\d+)")
SHORT = re.compile(r"-[^-]")


def severity(rule: str) -> str:
    return "should" if rule in SHOULD else "must"


def can(dump: dict, field: str) -> bool:
    """True when the dump's route supplies the field: recovered, or a parser model that kept it."""
    e = dump["extractor"]
    return field in e["recovered_fields"] or (
        e["kind"] not in HELP_KINDS and field not in e["lost_fields"]
    )


def version(dump: dict) -> tuple[int, int, int] | None:
    match = SEMVER.match(dump.get("tool_version", ""))
    return tuple(int(g) for g in match.groups()) if match else None


def index(dump: dict) -> tuple[dict, dict]:
    """Commands by path and args by (path, key), each with its RFC 6901 pointer."""
    cmds: dict = {}
    args: dict = {}

    def walk(node: dict, ptr: str) -> None:
        path = tuple(node["path"])
        cmds[path] = (node, ptr)
        for i, a in enumerate(node["args"]):
            if "long" in a:
                key = ("long", a["long"])
            elif "short" in a:
                key = ("short", a["short"])
            else:
                key = ("pos", a.get("position", 0))
            args[(path, key)] = (a, f"{ptr}/args/{i}")
        for i, c in enumerate(node["commands"]):
            walk(c, f"{ptr}/commands/{i}")

    walk(dump["root"], "/root")
    return cmds, args


def spellings(args: dict, path: tuple) -> dict:
    """Every flag spelling usable on a command, own or global on an ancestor, with its pointer."""
    out: dict = {}
    for (p, _key), (a, ptr) in args.items():
        if p != path and not (a.get("global") and path[: len(p)] == p):
            continue
        names = [a[k] for k in ("long", "short") if k in a]
        out.update({n: ptr for n in names})
        out.update({al["name"]: f"{ptr}/aliases/{i}" for i, al in enumerate(a.get("aliases", []))})
    return out


def has_window(dump: dict, *spells: str) -> bool:
    return any(r["status"] == "window" and r["old"] in spells for r in dump.get("retirements", []))


class Diff:
    """One baseline-versus-current comparison; collects changes, then joins them to the ledger."""

    def __init__(self, report: Report, base: dict, cur: dict, paths: tuple[str, str]) -> None:
        self.report, self.base, self.cur = report, base, cur
        self.base_path, self.cur_path = paths
        self.document = f"surface:{cur['tool']}"
        self.changes: list[dict] = []
        self.removals: list[tuple] = []
        self.breaking = False
        self.info = 0

    def need(self, rule: str, *fields: str) -> bool:
        """True when both dumps supply every field; else record did not run and say why."""
        for field in fields:
            if not (can(self.base, field) and can(self.cur, field)):
                self.report.missing(rule, f"field {field} not comparable")
                return False
        self.report.checked(rule)
        return True

    def add(  # noqa: PLR0913 - one keyword per change attribute
        self,
        code: str,
        pointer: str,
        subject: str,
        message: str,
        *,
        exp: bool = False,
        addition: bool = False,
        verdict: str | None = None,
    ) -> None:
        rule, default, _fields = CODES[code]
        verdict = verdict or default
        if exp:
            verdict = "INFO"
        if verdict == "INFO":
            self.info += 1
            return
        self.breaking |= verdict == "BREAKING"
        self.changes.append(
            {
                "document": self.document,
                "code": code,
                "pointer": pointer,
                "subjects": [subject],
                "rule": rule,
                "severity": severity(rule),
                "verdict": verdict,
                "message": message,
                "path": self.cur_path if addition else self.base_path,
            }
        )

    def removal(self, code: str, pointer: str, subject: str, spell: str, *, exp: bool) -> None:
        window = has_window(self.base, spell, f"{subject} {spell}".strip())
        if code == "G13" and window:
            self.info += 1
            return
        self.add(code, pointer, subject, f"{spell!r} removed", exp=exp)
        if not exp:
            self.removals.append((code, pointer, subject, spell, window))

    def compare(self) -> None:
        bc, ba = index(self.base)
        cc, ca = index(self.cur)
        self.commands(bc, cc)
        for path in bc.keys() & cc.keys():
            self.flags(path, bc[path][0], ba, ca, cc)
        self.operands_and_args(bc, ba, ca)
        self.env_and_exit()
        self.retirements(cc, ca)
        self.versions()

    def commands(self, bc: dict, cc: dict) -> None:
        self.report.checked("ARGS-EVO-02")
        gone = {p for p in bc if p not in cc}
        for path in sorted(gone):
            if path[:-1] in gone:
                continue
            node, ptr = bc[path]
            name = " ".join(path)
            self.removal("G01", ptr, name, name, exp=node.get("stability") == "experimental")
        hidden = self.need("ARGS-EVO-02", "hidden")
        for path in bc.keys() & cc.keys():
            (b, bptr), (c, _cptr), name = bc[path], cc[path], " ".join(path)
            exp = b.get("stability") == "experimental"
            if hidden and c.get("hidden") and not b.get("hidden"):
                window = has_window(self.cur, name)
                self.add(
                    "G01",
                    bptr,
                    name,
                    f"command {name!r} hidden" + ("" if window else " with no retirements row"),
                    exp=exp,
                    verdict="WARN" if window else "BREAKING",
                )
            if self.need("ARGS-EVO-02", "aliases"):
                kept = {a["name"] for a in c.get("aliases", [])}
                for i, a in enumerate(b.get("aliases", [])):
                    if a["name"] not in kept:
                        self.removal("G01", f"{bptr}/aliases/{i}", name, a["name"], exp=exp)
            if (
                self.need("ARGS-EVO-01", "output_mode")
                and "output_mode" in b
                and b["output_mode"] != c.get("output_mode")
            ):
                msg = f"output_mode {b['output_mode']} -> {c.get('output_mode', 'absent')}"
                self.add("G12", bptr, name, msg, exp=exp)
            if self.need("FAM-GATE-17", "summary") and b.get("summary") != c.get("summary"):
                self.add("D01", f"{bptr}/summary", name, "summary text changed", exp=exp)

    def flags(self, path: tuple, bcmd: dict, ba: dict, ca: dict, cc: dict) -> None:
        name = " ".join(path)
        exp_cmd = bcmd.get("stability") == "experimental"
        now = spellings(ca, path)
        for key, (a, ptr) in ba.items():
            if key[0] != path or key[1][0] == "pos":
                continue
            exp = exp_cmd or a.get("stability") == "experimental"
            names = [a[k] for k in ("long", "short") if k in a]
            names += [al["name"] for al in a.get("aliases", [])]
            for spell in names:
                if spell not in now:
                    code = "G03" if SHORT.fullmatch(spell) else "G02"
                    self.removal(code, ptr, name, spell, exp=exp)
        # a short letter bound to another long in the current dump is reassigned, never ledgerable
        self.report.checked("ARGS-EVO-05")
        bound = {
            a["short"]: a["long"]
            for k, (a, _p) in ba.items()
            if k[0] == path and "long" in a and "short" in a
        }
        for k, (a, ptr) in ca.items():
            if k[0] == path and "short" in a and "long" in a:
                old = bound.get(a["short"])
                if old and old != a["long"]:
                    self.direct(
                        "ARGS-EVO-05",
                        ptr,
                        f"short {a['short']} was bound to {old}, now {a['long']}",
                    )

    def direct(self, rule: str, pointer: str, message: str, path: str | None = None) -> None:
        self.report.finding(path or self.cur_path, rule, severity(rule), message, pointer=pointer)

    def operands_and_args(self, bc: dict, ba: dict, ca: dict) -> None:
        for key, (b, bptr) in ba.items():
            path = key[0]
            if path not in bc:
                continue
            name = " ".join(path)
            exp = b.get("stability") == "experimental" or bc[path][0].get("stability") == (
                "experimental"
            )
            if key not in ca:
                if key[1][0] == "pos" and self.need("ARGS-EVO-04", "arity", "passthrough"):
                    self.add("G07", bptr, name, f"operand {key[1][1]} removed", exp=exp)
                continue
            c = ca[key][0]
            if key[1][0] == "pos" and b["id"] != c["id"] and self.need("ARGS-EVO-04", "arity"):
                self.add("G07", bptr, name, f"operand {key[1][1]} order changed", exp=exp)
            self.arg_fields(name, b, c, bptr, exp)
        for key, (c, cptr) in ca.items():
            fresh = key not in ba and key[0] in bc and self.need("ARGS-EVO-04", "required")
            if fresh and c.get("required"):
                msg = f"required {c.get('long') or 'operand'} added"
                self.add("G04", cptr, " ".join(key[0]), msg, addition=True)

    def arg_fields(self, name: str, b: dict, c: dict, ptr: str, exp: bool) -> None:
        label = b.get("long") or b.get("short") or f"operand {b.get('position', 0)}"

        def add(code: str, msg: str) -> None:
            self.add(code, ptr, name, f"{label}: {msg}", exp=exp)

        if self.need("ARGS-EVO-04", "required") and c.get("required") and not b.get("required"):
            add("G04", "became required")
        if self.need("ARGS-EVO-01", "choices") and c.get("choices"):
            gone = [v for v in b.get("choices", []) if v not in c["choices"]]
            if gone:
                add("G05", f"choice removed {gone}")
        if self.need("ARGS-EVO-04", "value_type", "value_name"):
            if b.get("value_type") != c.get("value_type"):
                add("G06", f"value_type {b.get('value_type')} -> {c.get('value_type')}")
            elif ("long" in b or "short" in b) and bool(b.get("value_name")) != bool(
                c.get("value_name")
            ):
                add("G06", "switch and valued flag swapped")
        if self.need("ARGS-EVO-04", "arity", "passthrough"):
            lo, hi = b.get("arity", {}), c.get("arity", {})
            narrowed = bool(lo and hi) and (
                hi["min"] > lo["min"] or hi.get("max", 1 << 30) < lo.get("max", 1 << 30)
            )
            if narrowed or bool(b.get("passthrough")) != bool(c.get("passthrough")):
                add("G07", "arity narrowed or passthrough changed")
        if self.need("ARGS-EVO-01", "global") and b.get("global") and not c.get("global"):
            add("G08", "no longer global")
        if self.need("ARGS-EVO-03", "default_values") and b.get("default_values", []) != c.get(
            "default_values", []
        ):
            add("G09", f"default {b.get('default_values', [])} -> {c.get('default_values', [])}")
        if self.need("ARGS-EVO-01", "requirements", "conflicts"):
            for field in ("requirements", "conflicts"):
                new = [i for i in c.get(field, []) if i not in b.get(field, [])]
                if new:
                    add("G10", f"{field} gained {new}")
        if self.need("ARGS-EVO-01", "equals_required", "hyphen_values_allowed") and (
            (c.get("equals_required") and not b.get("equals_required"))
            or (b.get("hyphen_values_allowed") and not c.get("hyphen_values_allowed"))
        ):
            add("G11", "equals_required on or hyphen_values_allowed off")
        if self.need("FAM-GATE-17", "help") and b.get("help") != c.get("help"):
            self.add("D01", f"{ptr}/help", name, f"{label}: help text changed", exp=exp)

    def env_and_exit(self) -> None:
        if self.need("ARGS-EVO-02", "env_vars"):
            now = {e["name"] for e in self.cur.get("env_vars", [])}
            for i, e in enumerate(self.base.get("env_vars", [])):
                if e["name"] not in now:
                    self.removal("G13", f"/env_vars/{i}", "", e["name"], exp=False)
        if not self.need("ARGS-EVO-01", "exit_codes"):
            return
        old = {e["code"]: (e["name"], i) for i, e in enumerate(self.base.get("exit_codes", []))}
        new = {e["code"]: e["name"] for e in self.cur.get("exit_codes", [])}
        renumbered = {e["name"] for e in self.cur.get("exit_codes", [])}
        for code, (label, i) in old.items():
            if code not in new:
                kind = "R03" if label in renumbered else "R01"
                msg = f"exit code {code} {label} " + ("renumbered" if kind == "R03" else "removed")
                self.add(kind, f"/exit_codes/{i}", "", msg)
            elif new[code] != label:
                self.add("R02", f"/exit_codes/{i}", "", f"exit code {code} {label} -> {new[code]}")

    def retirements(self, cc: dict, ca: dict) -> None:
        """ARGS-EVO-05 reuse, ARGS-EVO-09 hard breaks, ARGS-EVO-22 missing replacements."""
        self.report.checked("ARGS-EVO-05")
        present = {" ".join(p) for p in cc}
        for (path, _key), (a, _ptr) in ca.items():
            for spell in [a.get(k) for k in ("long", "short")]:
                if spell:
                    present |= {spell, f"{' '.join(path)} {spell}".strip()}
        for i, row in enumerate(self.base.get("retirements", [])):
            if row["status"] == "removed" and row["old"] in present:
                self.direct(
                    "ARGS-EVO-05",
                    f"/retirements/{i}",
                    f"retired spelling {row['old']!r} is back in the current dump",
                    self.base_path,
                )
        known = {r["old"] for r in self.base.get("retirements", [])}
        self.report.checked("ARGS-EVO-22")
        for i, row in enumerate(self.cur.get("retirements", [])):
            fresh = row["status"] == "window" and row["old"] not in known
            if fresh and row.get("new") and row["new"] not in present:
                self.direct(
                    "ARGS-EVO-22",
                    f"/retirements/{i}",
                    f"window for {row['old']!r} names {row['new']!r}, absent from this dump",
                )

    def versions(self) -> None:
        bv, cv = version(self.base), version(self.cur)
        if cv is None:
            self.report.missing("ARGS-EVO-09", "field tool_version not comparable")
        else:
            self.report.checked("ARGS-EVO-09")
            for code, ptr, _subject, spell, window in self.removals:
                if cv[0] >= 1 and not window:
                    self.direct(
                        "ARGS-EVO-09",
                        ptr,
                        f"{code} removal of {spell!r} at {self.cur['tool_version']} has no "
                        "window row in the baseline",
                        self.base_path,
                    )
        if bv is None or cv is None:
            self.report.missing("ARGS-EVO-10", "field tool_version not comparable")
            return
        self.report.checked("ARGS-EVO-10")
        raised = cv[0] > bv[0] if bv[0] >= 1 else cv[:2] > bv[:2]
        if self.breaking and not raised:
            level = "major" if bv[0] >= 1 else "minor"
            self.direct(
                "ARGS-EVO-10",
                "/tool_version",
                f"BREAKING change at {self.base['tool_version']} -> {self.cur['tool_version']}: "
                f"raise the {level}",
            )


def main(argv: list[str]) -> int:
    parser = Parser(prog="surface_diff.py", description=__doc__.split("\n\n", 1)[0])
    add_common(parser, diff=True)
    parser.add_argument("--baseline", type=pathlib.Path, metavar="DUMP", help="release dump")
    parser.add_argument("--ledger", type=pathlib.Path, metavar="PATH", help="ledger.toml")
    parser.add_argument("current", nargs="*", type=pathlib.Path, metavar="CURRENT")
    args = parser.parse_args(argv)
    refuse_exemptions(args)
    if args.self_test:
        return self_test()
    fmt = output_format(args)
    if args.baseline is None or len(args.current) != 1:
        raise Usage("need --baseline DUMP and exactly one CURRENT dump")
    base, cur = load_surface(args.baseline), load_surface(args.current[0])
    if base["tool"] != cur["tool"]:
        raise Usage(f"tools differ: baseline {base['tool']!r}, current {cur['tool']!r}")
    vocabulary = load_vocabulary(args.vocabulary)
    ledger = load_ledger(args.ledger)
    report = Report(DECIDES)
    report.fidelity = [fidelity_line(base), fidelity_line(cur)]
    diff = Diff(report, base, cur, (display_path(args.baseline), display_path(args.current[0])))
    diff.compare()
    if args.ledger is None:
        report.missing("FAM-GATE-16", "ledger")
    ledger_gate(
        report,
        diff.changes,
        ledger,
        display_path(args.ledger) if args.ledger else "",
        {diff.document},
    )
    report.note(
        "verdicts",
        f"document={diff.document} direction=input safe={diff.info} "
        f"breaking={sum(c['verdict'] != 'DOC' for c in diff.changes)} undecidable=0 share=0%",
    )
    if family_tool(vocabulary, cur["tool"]) is None:  # foreign tool: every hit is a note
        for f in report.findings:
            report.note("info", f"{f['message']} (foreign tool)", rule=f["rule"], path=f["path"])
        report.findings = []
    report.checked("FAM-GATE-21")
    if report.findings:
        misses = args.baseline.parent / "KNOWN-MISSES.md"
        report.note("info", f"known misses: {display_path(misses)}", rule="FAM-GATE-21")
        if not misses.is_file():
            report.finding(
                display_path(misses),
                "FAM-GATE-21",
                severity("FAM-GATE-21"),
                "red run and no KNOWN-MISSES.md beside the baseline dump",
            )
    return report.emit(fmt, args.must_only)


RED_CODES = tuple(CODES)


def self_test() -> int:
    root = materialize_fixtures("surface_diff")
    cases = (
        sorted(p for p in root.iterdir() if (p / "case.toml").is_file()) if root.is_dir() else []
    )
    if not cases:
        raise Usage(f"no fixture directory under {display_path(root)}", "invalid_input")
    env = {"NO_COLOR": "1", **({"SYSTEMROOT": os.environ["SYSTEMROOT"]} if os.name == "nt" else {})}
    failed: list[str] = []
    red: set[str] = set()
    green: set[str] = set()
    for case in cases:
        spec = read_toml(case / "case.toml")
        plain = spec.get("plain", False)
        argv = [*spec["argv"], "--today", "2026-12-11"] + ([] if plain else ["--format", "json"])
        proc = subprocess.run(  # noqa: S603 - this script under sys.executable, fixture argv
            [sys.executable, "-I", str(pathlib.Path(__file__).resolve()), *argv],
            cwd=case,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=60,
            check=False,
        )
        problem = check_case(case.name, spec, proc, plain)
        if problem:
            failed.append(f"FAIL {case.name}: {problem}")
        elif spec["exit_code"] == 1:
            red.update(spec["rules"])
        elif case.name.endswith("-green"):
            green.update(spec["ran"])
    names = {c.name for c in cases}
    gaps = [f"no red case for {c}" for c in RED_CODES if f"{c.lower()}-red" not in names]
    gaps += [f"no red case for {r}" for r in DECIDES if r not in red and r != "FAM-GATE-22"]
    gaps += [f"no green twin for {r}" for r in DECIDES if r not in green and r != "FAM-GATE-22"]
    gaps += [
        f"missing case {n}"
        for n in (
            "usage-abbrev",
            "usage-missing-input",
            "usage-exemptions",
            "help-own",
            "plain-tail",
            "fam-gate-16-red",
        )
        if n not in names
    ]
    for line in failed + gaps:
        sys.stdout.write(line + "\n")
    code_gaps = any(g.startswith("no red case for") and g[-3:] in CODES for g in gaps)
    covered = sum(
        (r in red and r in green) if r != "FAM-GATE-22" else not code_gaps for r in DECIDES
    )
    sys.stdout.write(
        f"self-test: {len(cases) - len(failed)} cases passed, {covered} of {len(DECIDES)} rules covered\n"
    )
    return EXIT_FINDINGS if failed or gaps else EXIT_CLEAN


def check_case(name: str, spec: dict, proc: subprocess.CompletedProcess, plain: bool) -> str:
    if proc.returncode != spec["exit_code"]:
        return f"exit {proc.returncode}, expected {spec['exit_code']}: {proc.stderr[-200:]!r}"
    lacks = [s for s in spec.get("stderr_contains", []) if s not in proc.stderr.decode()]
    if lacks:
        return f"stderr lacks {lacks}"
    text = proc.stdout.decode("utf-8", "replace")
    if plain and spec["exit_code"] == 2:
        return "stdout not empty" if text else ""
    if spec.get("raw"):  # --help: no report, only the text
        gone = [s for s in spec.get("stdout_contains", []) if s not in text]
        return f"stdout lacks {gone}" if gone else ""
    if plain:
        lines = text.splitlines()
        if not lines or not lines[0].startswith("fidelity: "):
            return "first line is not the fidelity line"
        if not (lines[-2].startswith("ran: ") and lines[-1].startswith("did not run: ")):
            return "last two lines are not ran: and did not run:"
        gone = [s for s in spec.get("stdout_contains", []) if s not in text]
        return f"stdout lacks {gone}" if gone else ""
    doc = strict_loads(proc.stdout)
    if spec["exit_code"] == 2:
        return "" if "error" in doc else "no error document"
    rules = {f["rule"] for f in doc["findings"]}
    ran = {n["rule"] for n in doc["notes"] if n["type"] == "ran"}
    skipped = {n["rule"] for n in doc["notes"] if n["type"] == "did_not_run"}
    if rules != set(spec["rules"]):
        return f"finding rules {sorted(rules)}, expected {spec['rules']}"
    if not set(spec.get("ran", [])) <= ran:
        return f"ran lacks {sorted(set(spec['ran']) - ran)}"
    if not set(spec.get("did_not_run", [])) <= skipped:
        return f"did not run lacks {sorted(set(spec['did_not_run']) - skipped)}"
    code = name.removesuffix("-red").upper()
    named = any(f["message"].startswith(code + " ") for f in doc["findings"])
    if name.endswith("-red") and code in CODES and not named:
        return f"no finding message starts with {code}"
    return ""


if __name__ == "__main__":
    sys.exit(run(main, sys.argv[1:], "surface_diff.py"))
