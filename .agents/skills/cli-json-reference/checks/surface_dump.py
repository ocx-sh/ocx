#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Extract the argument surface of one tool into one surface.json v1; it decides no rule about the surface.

Two routes. `--extractor help` walks a binary's --help tree breadth first (clap, argparse and
cobra layouts, else a lower-fidelity `generic` layout that the fidelity line names) and runs the
binary once per node, from an empty directory. `--extractor argparse-ast` reads one Python file
with `ast` and never runs it; it follows ArgumentParser and a subclass of it, a parser held on an
attribute or returned from a function, subparsers, `parents=`, and a helper that takes the parser
(a sibling module's helper too). The dump goes to stdout or `-o PATH` and holds no timing, so two dumps of one binary are
byte-identical; the fidelity line, with the elapsed seconds, is the only stderr line of a
successful run. The script checks its own dump against surface.schema.json
and the provenance rule before writing, and a mismatch is exit 2, never a silent bad dump.

Rules its self-test proves (the extractor side of the rule, not a verdict on the tool):
FAM-GATE-25 (writer: provenance on every field, no lost field in any object), FAM-GATE-26 (row
filter and dropped-row counts), FAM-GATE-28 (a node is parsed when its help yields a heading or a
flag row, never by exit code), FAM-GATE-29 (documented markers versus heuristic guesses),
FAM-GATE-30 (layout profiles clap, argparse, cobra; argparse AST).

Does not decide: any rule about the surface (surface_lint.py does). Hidden flags (no completion
merge), constraint edges, switch defaults and value types on a help walk. Dynamic argparse source:
a non-literal help, default, choices, type, nargs, required or action moves that field to
lost_fields; a non-literal flag name, a loop that adds arguments, a non-literal subcommand name,
an imported helper, a receiver never seen built, or `parents=` of an unknown parser is a dropped
row (counted under suspect.dropped_rows.f2_count, no `dynamic` note: the schema has no slot for
one). A file that parses its argv by hand has no ArgumentParser and exits 2.
Runtime captures (argparse runtime, click, commander), a command list printed as comma-separated
words (npm) and fish completion merge are not read. The tool version is never probed: pass it
with `--tool-version X.Y.Z`.

Exit 0 dump written. Exit 1 dump written but incomplete: the node cap was hit or more than 10% of
candidate option rows were dropped. Exit 2 usage error, the binary did not start, the root help
did not parse, or the file did not parse. There is no --format, --must-only or --exemptions.
"""

from __future__ import annotations

import argparse
import ast
import collections
import copy
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # noqa: PTH100, PTH120 - python3 -I drops the script directory
sys.dont_write_bytecode = True

from _common import (  # noqa: E402
    EXIT_CLEAN,
    EXIT_FINDINGS,
    Parser,
    StrictJSONError,
    Usage,
    display_path,
    family_tool,
    fidelity_line,
    load_vocabulary,
    materialize_fixtures,
    read_json,
    read_toml,
    run,
    strict_loads,
    validate,
)

DECIDES = ("FAM-GATE-25", "FAM-GATE-26", "FAM-GATE-28", "FAM-GATE-29", "FAM-GATE-30")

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

HELP_RECOVERED = [
    "long", "short", "aliases", "value_name", "value_optional", "equals_required",
    "repeatable", "position", "default_values", "choices", "env", "negates", "summary", "help",
]  # fmt: skip
HELP_LOST = [
    "value_type", "required", "conflicts", "requirements", "overrides", "delimiter", "arity",
    "hidden", "deprecated", "global", "output_mode", "hyphen_values_allowed", "passthrough",
    "config_key", "stability", "exit_codes",
]  # fmt: skip
AST_RECOVERED = [
    "long", "short", "aliases", "value_name", "value_type", "value_optional", "repeatable",
    "arity", "required", "default_values", "choices", "hidden", "deprecated", "negates",
    "conflicts", "passthrough", "position", "help", "summary",
]  # fmt: skip
AST_LOST = [
    "delimiter", "env", "config_key", "global", "stability", "requirements", "overrides",
    "equals_required", "hyphen_values_allowed", "output_mode", "exit_codes",
]  # fmt: skip
NO_PROVENANCE = frozenset({"id", "path", "args", "commands", "help_probe", "provenance"})
DROP_LIMIT = 0.10
FLAG_START = re.compile(r"^--?\[?(?:no-\])?[A-Za-z0-9]")
BULLET = re.compile(r"^[-*•]\s+")
HEADING = re.compile(r"^([A-Za-z][A-Za-z ]*):\s*$")
GENERIC_HEADING = re.compile(r"^(?:([A-Za-z][^:]*):|([A-Z][A-Z0-9 /&'.-]*))\s*$")
NAME_RE = re.compile(r"^[A-Za-z0-9][\w.-]*$")
OPERAND_RE = re.compile(r"^[<\[]?[\w.-]+[>\]]?(\.\.\.)?$")
DURATION_RE = re.compile(r"^(\d+)(ms|s|m)$")
VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+([-+].*)?$")


def snake(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_") or "arg"


def indent(line: str) -> int:
    return len(line) - len(line.lstrip(" "))


# ---------------------------------------------------------------- help parsing


def section_kind(title: str) -> str:
    low = title.lower()
    if "command" in low:
        return "commands"
    if low.endswith(("options", "flags")) or low == "optional arguments":
        return "options"
    if low in ("arguments", "positional arguments"):
        return "positional"
    return "other"


def split_help(text: str, layout: str = "") -> tuple[str, list[tuple[str, list[str]]]]:
    """Return (summary, [(kind, lines)]) for one help text (FAM-GATE-30 profiles)."""
    header: list[str] = []
    sections: list[tuple[str, list[str]]] = []
    generic = layout == "generic"
    for line in text.replace("\r", "").split("\n"):
        heading = (GENERIC_HEADING if generic else HEADING).match(line)
        if heading:
            sections.append((section_kind(heading.group(1) or heading.group(2)), []))
        elif generic and not sections and FLAG_START.match(line.strip()):
            sections.append(("options", [line]))  # flag rows before any heading, as git -h prints
        elif sections:
            sections[-1][1].append(line)
        else:
            header.append(line)
    summary, skipping = "", False
    for line in header:
        if re.match(r"(?i)usage:", line):
            skipping = True
        elif not line.strip():
            skipping = False
        elif not skipping and not summary:
            summary = line.strip()
    return summary, sections


def parse_options(lines: list[str], layout: str, counts: dict) -> list[dict]:
    """Option rows by the FAM-GATE-26 filter; junk rows are counted by class."""
    live = [ln for ln in lines if ln.strip()]
    bases = [indent(ln) for ln in live if FLAG_START.match(ln.strip())]
    base = min(bases) if bases else (indent(live[0]) if live else 0)
    rows: list[dict] = []
    cur: dict | None = None
    in_values = False
    for line in live:
        ind, s = indent(line), line.strip()
        is_flag = bool(FLAG_START.match(s))
        near = ind <= base + 2 or (
            layout in ("clap", "cobra", "generic") and ind <= base + 4 and s.startswith("--")
        )
        if is_flag and near:
            parts = re.split(r"\s{2,}", s, maxsplit=1)
            cur = {"spec": parts[0], "desc": parts[1:], "values": []}
            rows.append(cur)
            in_values = False
        elif is_flag:
            counts["f3"] += 1
            if cur:
                cur["desc"].append(s)
        elif BULLET.match(s):
            if in_values and cur and ind > base + 2:
                cur["values"].append(BULLET.sub("", s).split()[0].strip("`:"))
            else:
                counts["f1" if ind > base + 2 else "f2"] += 1
        elif ind < base:
            if layout != "generic":
                break
        else:
            in_values = bool(re.match(r"(?i)possible values:?", s))
            if cur and not in_values:
                cur["desc"].append(s)
    return rows


def command_row(line: str) -> dict | None:
    parts = re.split(r"\s{2,}", line.strip(), maxsplit=1)
    names = [n.strip(" :,") for n in re.split(r",\s*", parts[0])]
    if not all(NAME_RE.match(n) for n in names):
        return None
    return {"name": names[0], "aliases": names[1:], "desc": parts[1] if len(parts) > 1 else ""}


def parse_commands(lines: list[str], layout: str = "") -> list[dict]:
    # An unindented line after the rows is a trailing note ("Use ... for more information"), not a row.
    live = [ln for ln in lines if ln.strip() and indent(ln) > 0]
    base = min((indent(ln) for ln in live), default=0)
    rows = [command_row(ln) for ln in live if indent(ln) <= base]
    return [r for r in rows if r and (layout != "generic" or r["desc"])]


def parse_positional(lines: list[str]) -> tuple[list[dict], list[dict]]:
    """Operand rows, and the commands an argparse `{a,b}` line introduces."""
    live = [ln for ln in lines if ln.strip()]
    base = min((indent(ln) for ln in live), default=0)
    operands: list[dict] = []
    commands: list[dict] = []
    brace_ind: int | None = None
    names: list[str] = []
    cmd_base: int | None = None
    for line in live:
        ind, s = indent(line), line.strip()
        brace = re.match(r"^\{([^}]*)\}", s)
        if brace:
            brace_ind, cmd_base = ind, None
            names = [n.strip() for n in brace.group(1).split(",") if n.strip()]
        elif brace_ind is not None and ind > brace_ind:
            cmd_base = ind if cmd_base is None else cmd_base
            row = command_row(line) if ind <= cmd_base else None
            if row:
                commands.append(row)
        elif ind <= base:
            brace_ind = None
            parts = re.split(r"\s{2,}", s, maxsplit=1)
            if OPERAND_RE.match(parts[0]):
                operands.append({"spec": parts[0], "desc": parts[1:], "values": []})
        elif operands:
            operands[-1]["desc"].append(s)
    if names and not commands:
        commands = [{"name": n, "aliases": [], "desc": ""} for n in names if NAME_RE.match(n)]
    return operands, commands


def parse_spec(spec: str, layout: str) -> dict:
    """Flag tokens and the value shape of one option spec column."""
    info: dict = {"shorts": [], "longs": [], "route": {}}
    value = ""
    for part in re.split(r",\s+(?=-)", spec):
        m = re.match(r"^(-[A-Za-z0-9]|--(?:\[no-\])?[A-Za-z0-9][\w-]*)(.*)$", part.strip())
        if not m:
            continue
        token, rest = m.group(1), m.group(2).strip()
        info["longs" if token.startswith("--") else "shorts"].append(token)
        value = value or rest
    if value.endswith("..."):
        info["repeatable"] = True
        value = value[:-3].strip()
    equals = value.startswith("=")
    optional = re.match(r"^\[=\s*<?([^\]>]+)>?\]$", value)
    if optional:
        info.update(value_name=optional.group(1), value_optional=True, equals_required=True)
    elif re.match(r"^=?<([^>]+)>$", value):
        info["value_name"] = value.strip("=<>")
        if equals:
            info["equals_required"] = True
    elif re.match(r"^\{[^}]*\}$", value):
        info["value_name"] = value
        if layout in ("argparse", "cobra"):
            info["brace_choices"] = [c.strip() for c in value[1:-1].split(",") if c.strip()]
    elif bracketed := re.match(r"^\[<?([A-Za-z_][\w.-]*)>?\]$", value):
        # `--x [<NAME>]` or `--x [NAME]`: an optional value, never a one-item choice list
        info.update(value_name=bracketed.group(1), value_optional=True, equals_required=False)
    elif re.match(r"^\[[^\]=][^\]]*\]$", value):
        info["value_name"] = value[1:-1]
        info["heuristic_choices"] = [c.strip() for c in value[1:-1].split("|") if c.strip()]
    elif re.match(r"^[A-Za-z_][\w.-]*$", value):
        info["value_name"] = value
    return info


def read_markers(text: str) -> dict:
    """Documented markers (FAM-GATE-29); backticks and a trailing = are allowed."""
    t = text.replace("`", "")
    found: dict = {}
    m = re.search(r"\[default:\s*([^\]]*?)\s*\]", t) or re.search(
        r"\(default[: ]\s*\"?([^\")]*?)\"?\s*\)", t
    )
    if m and m.group(1):
        found["default"] = m.group(1)
    m = re.search(r"\[possible values:\s*([^\]]*)\]", t) or re.search(
        r"\((?:choices|possible values):\s*([^)]*)\)", t
    )
    if m:
        found["choices"] = [c.split(":")[0].strip() for c in m.group(1).split(",") if c.strip()]
    m = re.search(r"\[aliases:\s*([^\]]*)\]", t)
    if m:
        found["aliases"] = [a.strip() for a in m.group(1).split(",") if a.strip()]
    m = re.search(r"\[env:\s*([A-Za-z_][A-Za-z0-9_]*)=?[^\]]*\]", t)
    if m:
        found["env"] = m.group(1)
    if "default" not in found:
        m = re.search(r"(?i)\bdefaults?(?: is| to|:)\s+[`\"']([^`\"']+)[`\"']", text) or re.search(
            r"(?i)\bdefaults?(?: is| to)\s+(\d+(?:\.\d+)?|true|false)\b", text
        )
        if m:
            found["prose_default"] = m.group(1)
    return found


def set_field(obj: dict, name: str, value: object, route: str) -> None:
    obj[name] = value
    obj.setdefault("provenance", {})[name] = route


def expand_no(long: str) -> list[str]:
    return (
        [long.replace("[no-]", "", 1), long.replace("[no-]", "no-", 1)]
        if "[no-]" in long
        else [long]
    )


def make_options(rows: list[dict], layout: str, counts: dict, registry: dict) -> list[dict]:
    args: list[dict] = []
    for row in rows:
        info = parse_spec(row["spec"], layout)
        if not info["longs"] and not info["shorts"]:
            continue
        text = " ".join(row["desc"]).strip()
        marks = read_markers(text)
        if "choices" not in marks and row["values"]:
            marks["choices"] = row["values"]
        for long in expand_no(info["longs"][0]) if info["longs"] else [None]:
            args.append(one_option(info, long, text, marks, (counts, registry)))
    return args


def one_option(info: dict, long: str | None, text: str, marks: dict, ctx: tuple) -> dict:
    counts, registry = ctx
    arg: dict = {"id": snake(long or info["shorts"][0])}
    negative = bool(long and info["longs"] and "[no-]" in info["longs"][0] and "--no-" in long)
    if long:
        set_field(arg, "long", long, "help")
    if info["shorts"]:
        set_field(arg, "short", info["shorts"][0], "help")
    extra = [a for a in info["longs"][1:]] + [a for a in marks.get("aliases", [])]
    if extra:
        set_field(arg, "aliases", [{"name": a} for a in extra], "help")
    if not negative:
        for key in ("value_name", "value_optional", "equals_required", "repeatable"):
            if key in info:
                set_field(arg, key, info[key], "help")
        if "default" in marks:
            set_field(arg, "default_values", [marks["default"]], "help")
        elif "prose_default" in marks:
            set_field(arg, "default_values", [marks["prose_default"]], "prose")
            counts["prose"] += 1
        choices = marks.get("choices") or info.get("brace_choices")
        if choices:
            set_field(arg, "choices", choices, "help")
        elif info.get("heuristic_choices"):
            set_field(arg, "choices", info["heuristic_choices"], "heuristic")
            counts["heuristic"] += 1
    if "env" in marks:
        set_field(arg, "env", marks["env"], "help")
    if text:
        set_field(arg, "help", text, "help")
    kind = registry.get(long) if long else None
    if kind:
        set_field(arg, "value_type", kind, "registry")
    return arg


def make_operands(rows: list[dict]) -> list[dict]:
    args = []
    for position, row in enumerate(rows):
        name = row["spec"].removesuffix("...").strip("<>[]")
        arg: dict = {"id": snake(name)}
        set_field(arg, "value_name", name, "help")
        if row["spec"].endswith("..."):
            set_field(arg, "repeatable", True, "help")
        set_field(arg, "position", position, "help")
        text = " ".join(row["desc"]).strip()
        if text:
            set_field(arg, "help", text, "help")
        args.append(arg)
    return args


def link_negations(args: list[dict]) -> None:
    by_long = {a["long"]: a for a in args if "long" in a}
    for arg in args:
        positive = by_long.get(arg.get("long", "").replace("--no-", "--", 1))
        if arg.get("long", "").startswith("--no-") and positive:
            set_field(arg, "negates", positive["id"], "help")


def unique_ids(args: list[dict]) -> None:
    seen: dict[str, int] = {}
    for arg in args:
        seen[arg["id"]] = seen.get(arg["id"], 0) + 1
        if seen[arg["id"]] > 1:
            arg["id"] = f"{arg['id']}_{seen[arg['id']]}"


def parse_help(text: str, layout: str, registry: dict) -> dict:
    """One node's help: summary, args, command rows, counters; parsed means a heading or flag row."""
    summary, sections = split_help(text, layout)
    counts = {"f1": 0, "f2": 0, "f3": 0, "prose": 0, "heuristic": 0}
    option_rows: list[dict] = []
    operand_rows: list[dict] = []
    commands: list[dict] = []
    for found, lines in sections:
        # generic: a flag row is an option row under any heading
        has_flag = layout == "generic" and any(FLAG_START.match(s.strip()) for s in lines)
        kind = "options" if found == "other" and has_flag else found
        if kind == "options":
            option_rows += parse_options(lines, layout, counts)
        elif kind == "commands":
            commands += parse_commands(lines, layout)
        elif kind == "positional":
            operands, cmds = parse_positional(lines)
            operand_rows += operands
            commands += cmds
    args = make_options(option_rows, layout, counts, registry) + make_operands(operand_rows)
    link_negations(args)
    unique_ids(args)
    parsed = bool(option_rows or commands or operand_rows)
    return {
        "summary": summary,
        "args": args,
        "commands": commands,
        "counts": counts,
        "accepted": len(option_rows),
        "parsed": parsed,
        "sections": len(sections),
    }


def detect_layout(text: str) -> str:
    if re.search(r"(?m)^usage:", text) and re.search(r"(?m)^(options|optional arguments):", text):
        return "argparse"
    if re.search(r"(?m)^Usage:", text) and re.search(r"(?m)^(Available Commands|Flags):", text):
        return "cobra"
    if re.search(r"(?m)^Usage:", text) and re.search(r"(?m)^(Commands|Options):", text):
        return "clap"
    if any(GENERIC_HEADING.match(ln) or FLAG_START.match(ln.strip()) for ln in text.split("\n")):
        return "generic"  # lower fidelity: the fidelity line names the layout
    first = next((ln.strip() for ln in text.split("\n") if ln.strip()), "")[:80]
    raise Usage(
        f"no layout profile matches the root help (it begins {first!r}): pass --layout, "
        "or the binary named a shim that needs HOME: name the real binary",
        "invalid_input",
    )


# ------------------------------------------------------------------ help walk


def child_env(home: str) -> dict:
    env = {"PATH": os.environ.get("PATH", ""), "HOME": home, "USERPROFILE": home}
    if os.name == "nt":
        env["SYSTEMROOT"] = os.environ.get("SYSTEMROOT", "")
    env.update(NO_COLOR="1", TERM="dumb", PAGER="cat", COLUMNS="200")
    return env


def invoke(argv: list[str], env: dict, cwd: str, timeout: float) -> tuple[int, str, str]:
    """Run one help invocation; return (exit code, stream, text). Never a shell string."""
    try:
        proc = subprocess.run(  # noqa: S603
            argv, capture_output=True, stdin=subprocess.DEVNULL, timeout=timeout,
            env=env, cwd=cwd, check=False,
        )  # fmt: skip
    except subprocess.TimeoutExpired:
        return 124, "stderr", ""
    except OSError as err:
        raise Usage(f"cannot start {argv[0]}: {err.strerror}") from None
    out = proc.stdout.decode("utf-8", "replace")
    err = proc.stderr.decode("utf-8", "replace")
    stream = "stdout" if out.strip() else "stderr"
    return proc.returncode % 256, stream, out if stream == "stdout" else err


def help_node(path: list[str], probe: tuple[int, str], parsed: dict, row: dict | None) -> dict:
    node: dict = {"path": list(path)}
    summary = (row or {}).get("desc") or parsed["summary"]
    if summary:
        set_field(node, "summary", summary, "help")
    if row and row["aliases"]:
        set_field(node, "aliases", [{"name": a} for a in row["aliases"]], "help")
    node["help_probe"] = {"exit_code": probe[0], "stream": probe[1]}
    node["args"] = parsed["args"]
    node["commands"] = []
    return node


def help_walk(
    opts: argparse.Namespace, vocabulary: dict | None, tool: str
) -> tuple[dict, int, int, float]:
    binary = list(opts.operands)
    if not binary:
        raise Usage("--extractor help needs the binary after --")
    if os.sep in binary[0] or (os.altsep and os.altsep in binary[0]):
        binary[0] = os.path.abspath(binary[0])  # noqa: PTH100 - the walk runs from an empty directory
    registry = {
        r["name"]: r["type"]
        for r in (vocabulary or {"flag": []})["flag"]
        if r["type"] != "reserved"
    }
    started = time.monotonic()
    with tempfile.TemporaryDirectory() as cwd, tempfile.TemporaryDirectory() as home:
        env = child_env(home)
        layout = opts.layout
        queue: collections.deque = collections.deque([([], None, None)])
        walked = invocations = accepted = dropped = prose = heuristic = 0
        f_counts = {"f1": 0, "f2": 0, "f3": 0}
        root: dict | None = None
        texts: list[str] = []
        capped = False
        while queue:
            if walked >= opts.max_nodes:
                capped = True
                break
            path, parent, row = queue.popleft()
            code, stream, text = invoke(binary + path + [opts.help_flag], env, cwd, opts.timeout)
            invocations += 1
            texts.append(text)
            if layout == "auto":
                layout = detect_layout(text) if text.strip() else "auto"
                if layout == "auto":
                    raise Usage("the root help is empty: pass --layout", "invalid_input")
            parsed = parse_help(text, layout, registry)
            if parent is None and not parsed["parsed"]:
                raise Usage(
                    "the root help did not parse (no heading, flag row or command)", "invalid_input"
                )
            node = help_node(path, (code, stream), parsed, row)
            if parent is None:
                root = node
            else:
                parent["commands"].append(node)
            walked += 1
            accepted += parsed["accepted"]
            for key in f_counts:
                f_counts[key] += parsed["counts"][key]
            prose += parsed["counts"]["prose"]
            heuristic += parsed["counts"]["heuristic"]
            if not parsed["parsed"]:
                accepted += 1
                dropped += 1
            queue.extend(
                ([*path, r["name"]], node, r) for r in parsed["commands"] if r["name"] != "help"
            )
    dropped += sum(f_counts.values())
    seconds = time.monotonic() - started
    lost = [f for f in HELP_LOST if not (f == "value_type" and registry)]
    extractor = {
        "kind": "help", "framework": layout, "help_flag": opts.help_flag, "node_count": walked,
        "invocation_count": invocations, "capped": capped,
        "recovered_fields": list(HELP_RECOVERED), "lost_fields": lost,
        "suspect": suspect(f_counts, prose, heuristic, dropped - sum(f_counts.values())),
        "crosscheck": {"kind": "none"},
    }  # fmt: skip
    dump = {"schema_version": 1, "tool": tool, "extractor": extractor, "root": root}
    env_vars = env_rows(root, texts, tool, vocabulary)
    if env_vars:
        dump["env_vars"] = env_vars
    return dump, dropped, accepted + sum(f_counts.values()), seconds


def suspect(f_counts: dict, prose: int, heuristic: int, unparsed: int) -> dict:
    return {
        "dropped_rows": {
            "f1_count": f_counts["f1"],
            "f2_count": f_counts["f2"] + unparsed,
            "f3_count": f_counts["f3"],
        },
        "prose_default_count": prose,
        "heuristic_choice_count": heuristic,
    }


def all_args(node: dict):
    yield from node["args"]
    for child in node["commands"]:
        yield from all_args(child)


def env_rows(root: dict, texts: list[str], tool: str, vocabulary: dict | None) -> list[dict]:
    prefix = (family_tool(vocabulary, tool) or {}).get("env_prefix") or re.sub(
        r"\W", "_", tool
    ).upper()
    names: dict[str, str | None] = {}
    for arg in all_args(root):
        if "env" in arg:
            names.setdefault(arg["env"], arg.get("long"))
    for text in texts:
        for name in re.findall(rf"\b{re.escape(prefix)}_[A-Z0-9_]+\b", text):
            names.setdefault(name.rstrip("_"), None)
    rows = []
    for name, flag in names.items():
        row = {"name": name}
        if flag:
            row["flag"] = flag
        row["source"] = "prose"
        rows.append(row)
    return rows


# ---------------------------------------------------------------- argparse AST

TYPE_MAP = {"int": "int", "float": "float", "str": "string", "Path": "path", "PurePath": "path"}
SWITCH_ACTIONS = {"store_true", "store_false", "store_const", "help", "version"}


def tail_name(node: ast.AST) -> str:
    if isinstance(node, ast.Attribute):
        return node.attr
    return node.id if isinstance(node, ast.Name) else ""


def literal(node: ast.AST | None) -> tuple[bool, object]:
    if isinstance(node, ast.Constant):
        return True, node.value
    if isinstance(node, (ast.List, ast.Tuple, ast.Set)):
        items = [literal(e) for e in node.elts]
        if all(ok for ok, _ in items):
            return True, [v for _, v in items]
    return False, None


PARSER_METHODS = frozenset(
    {"add_argument", "add_subparsers", "add_parser", "add_argument_group"}
    | {"add_mutually_exclusive_group"}
)


def functions(tree: ast.AST) -> dict[str, ast.FunctionDef]:
    """Every function by name; a helper that takes a parser is inlined at its call sites."""
    return {n.name: n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef)}


def helper_params(fn: ast.FunctionDef) -> list[str]:
    """The parameters of fn that it calls an argparse method on."""
    used = {
        ast.unparse(c.func.value)
        for c in ast.walk(fn)
        if isinstance(c, ast.Call)
        and isinstance(c.func, ast.Attribute)
        and c.func.attr in PARSER_METHODS
    }
    return [a.arg for a in fn.args.args if a.arg in used]


class AstWalk(ast.NodeVisitor):
    """Follow ArgumentParser (and a subclass of it), add_subparsers, add_parser and add_argument.

    Receivers are tracked by their source text, so `self.parser` works like `parser`. A helper
    function that takes the parser is inlined at each call that passes a known parser. A call it
    cannot follow (an imported helper, a receiver it never saw built) counts as a dropped row.
    """

    def __init__(self, tree: ast.AST, directory: pathlib.Path) -> None:
        self.funcs = functions(tree)
        self.imported: set[str] = set()
        trees = [tree]
        for imp in (n for n in ast.walk(tree) if isinstance(n, ast.ImportFrom)):
            names = {a.asname or a.name for a in imp.names}
            sibling = directory / f"{imp.module}.py" if imp.module and not imp.level else None
            try:  # a sibling module is read as source too, never imported
                other = ast.parse(sibling.read_bytes()) if sibling and sibling.is_file() else None
            except (OSError, SyntaxError, ValueError):
                other = None
            if other is None:
                self.imported |= names
                continue
            trees.append(other)
            self.funcs |= {n: f for n, f in functions(other).items() if n in names}
        self.helpers = {n for n, f in self.funcs.items() if helper_params(f)}
        self.inlined: set[str] = set()
        self.stack: list[str] = []
        self.returns: dict[str, dict] = {}
        self.classes = {"ArgumentParser"}
        for n in (c for t in trees for c in ast.walk(t) if isinstance(c, ast.ClassDef)):
            if any(tail_name(b) in self.classes for b in n.bases):
                self.classes.add(n.name)
        # shortcut: an imported name ending in Parser is read as an ArgumentParser subclass
        self.classes |= {n for n in self.imported if n.endswith("Parser")}
        self.parsers: dict[str, dict] = {}
        self.subs: dict[str, dict] = {}
        self.groups: dict[str, tuple[dict, list | None]] = {}
        self.root: dict | None = None
        self.dyn: set[str] = set()
        self.dropped = 0
        self.accepted = 0
        self.loop = 0
        self.exclusive: list[list[dict]] = []

    # structure
    def new_node(self, path: list[str], call: ast.Call, summary_key: str) -> dict:
        kw = {k.arg: k.value for k in call.keywords if k.arg}
        cmd: dict = {"path": path}
        ok, summary = literal(kw.get(summary_key) or kw.get("description"))
        if ok and isinstance(summary, str):
            set_field(cmd, "summary", summary, "native")
        elif summary_key in kw:
            self.dyn.add("summary")
        ok, aliases = literal(kw.get("aliases"))
        if ok and aliases:
            set_field(cmd, "aliases", [{"name": str(a)} for a in aliases], "native")
        elif "aliases" in kw:
            self.dyn.add("aliases")
        parents = kw.get("parents")
        keys = (
            [ast.unparse(e) for e in parents.elts]
            if isinstance(parents, (ast.List, ast.Tuple))
            else []
        )
        parent_nodes = [self.parsers[k] for k in keys if k in self.parsers]
        if "parents" in kw and (len(parent_nodes) != len(keys) or not keys):
            self.dropped += 1
        if tail_name(kw.get("help")) == "SUPPRESS":
            set_field(cmd, "hidden", True, "native")
        if literal(kw.get("deprecated")) == (True, True):
            set_field(cmd, "deprecated", True, "native")
        cmd["args"], cmd["commands"] = [], []
        bare = literal(kw.get("add_help")) == (True, False)
        node = {"cmd": cmd, "pos": 0, "ids": set(), "bare": bare}
        if not bare:
            self.put_help(node)
        for parent in parent_nodes:  # arguments a parent parser already holds
            for arg in parent["cmd"]["args"]:
                if arg["id"] not in node["ids"]:
                    node["ids"].add(arg["id"])
                    cmd["args"].append(copy.deepcopy(arg))
        return node

    def visit_FunctionDef(self, fn: ast.FunctionDef) -> None:
        if fn.name in self.helpers:  # walked where it is called, with its parameter bound
            return
        self.stack.append(fn.name)
        self.generic_visit(fn)
        self.stack.pop()

    def visit_Return(self, ret: ast.Return) -> None:
        node = self.parsers.get(ast.unparse(ret.value)) if ret.value else None
        if node and self.stack:
            self.returns[self.stack[-1]] = node
        self.generic_visit(ret)

    def visit_Assign(self, assign: ast.Assign) -> None:
        call = assign.value
        if (
            len(assign.targets) == 1
            and isinstance(assign.targets[0], (ast.Name, ast.Attribute))
            and isinstance(call, ast.Call)
        ):
            var, tail = ast.unparse(assign.targets[0]), tail_name(call.func)
            recv = ast.unparse(call.func.value) if isinstance(call.func, ast.Attribute) else ""
            if tail in self.classes:
                node = self.new_node([], call, "description")
                self.parsers[var] = node
                if self.root is None or (self.root["bare"] and not node["bare"]):
                    self.root = node
            elif tail == "add_subparsers" and recv in self.parsers:
                self.subs[var] = self.parsers[recv]
            elif tail == "add_parser" and recv in self.subs:
                self.add_parser(var, call, self.subs[recv])
            elif tail in ("add_argument_group", "add_mutually_exclusive_group"):
                owner = self.parsers.get(recv) or (
                    self.groups[recv][0] if recv in self.groups else None
                )
                if owner:
                    members: list | None = [] if tail == "add_mutually_exclusive_group" else None
                    self.groups[var] = (owner, members)
                    if members is not None:
                        self.exclusive.append(members)
            elif isinstance(call.func, ast.Name) and call.func.id in self.returns:
                self.parsers[var] = self.returns[call.func.id]
        self.generic_visit(assign)

    def add_parser(self, var: str, call: ast.Call, parent: dict) -> None:
        ok, name = literal(call.args[0]) if call.args else (False, None)
        if not (ok and isinstance(name, str)):
            self.dropped += 1
            return
        node = self.new_node([*parent["cmd"]["path"], name], call, "help")
        parent["cmd"]["commands"].append(node["cmd"])
        self.parsers[var] = node

    def visit_For(self, node: ast.AST) -> None:
        self.loop += 1
        self.generic_visit(node)
        self.loop -= 1

    visit_While = visit_AsyncFor = visit_ListComp = visit_SetComp = visit_GeneratorExp = visit_For

    def visit_Call(self, call: ast.Call) -> None:
        if tail_name(call.func) == "add_argument" and isinstance(call.func, ast.Attribute):
            recv = ast.unparse(call.func.value)
            chain = call.func.value
            if (  # sub.add_parser("name").add_argument(...)
                isinstance(chain, ast.Call)
                and tail_name(chain.func) == "add_parser"
                and isinstance(chain.func, ast.Attribute)
                and recv not in self.parsers
                and ast.unparse(chain.func.value) in self.subs
            ):
                self.add_parser(recv, chain, self.subs[ast.unparse(chain.func.value)])
            members = None
            node = self.parsers.get(recv)
            if recv in self.groups:
                node, members = self.groups[recv]
            if node:
                self.add_argument(node, call, members)
            else:
                self.dropped += 1  # a receiver this walk never saw built
        elif isinstance(call.func, ast.Name):
            self.helper_call(call, call.func.id)
        self.generic_visit(call)

    def helper_call(self, call: ast.Call, name: str) -> None:
        bound = [
            a for a in call.args if ast.unparse(a) in {*self.parsers, *self.subs, *self.groups}
        ]
        if name in self.imported and bound:
            self.dropped += 1  # its add_argument calls live in another file
        fn = self.funcs.get(name)
        if not fn or name not in self.helpers or name in self.stack or not bound:
            return
        self.inlined.add(name)
        saved: list[tuple[dict, str, object]] = []
        for param, arg in zip((a.arg for a in fn.args.args), call.args, strict=False):
            for table in (self.parsers, self.subs, self.groups):
                if ast.unparse(arg) in table:
                    saved.append((table, param, table.get(param)))
                    table[param] = table[ast.unparse(arg)]
        self.stack.append(name)
        for stmt in fn.body:
            self.visit(stmt)
        self.stack.pop()
        for table, param, old in reversed(saved):
            if old is None:
                table.pop(param, None)
            else:
                table[param] = old

    def unfollowed_helpers(self) -> None:
        """A helper no call fed a known parser: its add_argument calls are dropped rows."""
        for name in self.helpers - self.inlined:
            self.dropped += sum(
                isinstance(c, ast.Call) and tail_name(c.func) == "add_argument"
                for c in ast.walk(self.funcs[name])
            )

    # arguments
    def put_help(self, node: dict) -> None:
        node["ids"].add("help")
        out = {"id": "help"}
        set_field(out, "long", "--help", "native")
        set_field(out, "short", "-h", "native")
        set_field(out, "value_type", "bool", "native")
        set_field(out, "arity", {"min": 0, "max": 0}, "native")
        set_field(out, "help", "show this help message and exit", "native")
        node["cmd"]["args"].append(out)

    def add_argument(self, node: dict, call: ast.Call, members: list | None) -> None:
        names = [literal(a) for a in call.args]
        kw = {k.arg: k.value for k in call.keywords if k.arg}
        if (
            not call.args
            or not all(ok and isinstance(v, str) for ok, v in names)
            or any(k.arg is None for k in call.keywords)
        ):
            self.dropped += 1
            return
        if self.loop:
            self.dropped += 1
            return
        self.accepted += 1
        strs = [v for _, v in names]
        dashed = [n for n in strs if n.startswith("-")]
        longs = [n for n in dashed if n.startswith("--")]
        shorts = [n for n in dashed if not n.startswith("--") and len(n) == 2]
        arg: dict = {}
        ok, dest = literal(kw.get("dest"))
        base = dest if ok and isinstance(dest, str) else (longs or dashed or strs)[0].lstrip("-")
        arg["id"] = snake(base)
        if arg["id"] in node["ids"]:
            arg["id"] += "_2"
        node["ids"].add(arg["id"])
        action = (
            tail_name(kw["action"])
            if "action" in kw and not isinstance(kw["action"], ast.Constant)
            else ""
        )
        if isinstance(kw.get("action"), ast.Constant):
            action = str(kw["action"].value)
        if dashed:
            if longs:
                set_field(arg, "long", longs[0], "native")
            if shorts:
                set_field(arg, "short", shorts[0], "native")
            extra = longs[1:] + [n for n in dashed if n not in longs and n not in shorts]
            if extra:
                set_field(arg, "aliases", [{"name": n} for n in extra], "native")
        self.value_fields(arg, kw, action, bool(dashed), (base, node))
        self.common_fields(arg, kw, bool(dashed))
        node["cmd"]["args"].append(arg)
        if members is not None:
            members.append(arg)
        if action == "BooleanOptionalAction" and longs:
            neg = {"id": "no_" + arg["id"]}
            set_field(neg, "long", longs[0].replace("--", "--no-", 1), "native")
            set_field(neg, "value_type", "bool", "native")
            set_field(neg, "arity", {"min": 0, "max": 0}, "native")
            set_field(neg, "negates", arg["id"], "native")
            node["cmd"]["args"].append(neg)
        if not dashed:
            set_field(arg, "value_name", str(literal(kw.get("metavar"))[1] or strs[0]), "native")
            set_field(arg, "position", node["pos"], "native")
            node["pos"] += 1

    def value_fields(self, arg: dict, kw: dict, action: str, is_flag: bool, ctx: tuple) -> None:
        base, _ = ctx
        if is_flag and action in SWITCH_ACTIONS | {"count", "BooleanOptionalAction"}:
            set_field(arg, "value_type", "count" if action == "count" else "bool", "native")
            set_field(arg, "arity", {"min": 0, "max": 0}, "native")
            return
        ok, metavar = literal(kw.get("metavar"))
        if is_flag:
            set_field(arg, "value_name", str(metavar) if ok and metavar else base.upper(), "native")
        type_node = kw.get("type")
        kind = (
            ("enum" if "choices" in kw else "string")
            if type_node is None
            else TYPE_MAP.get(tail_name(type_node))
        )
        if kind:
            set_field(arg, "value_type", kind, "native")
        else:
            self.dyn.add("value_type")
        nargs_ok, nargs = literal(kw.get("nargs")) if "nargs" in kw else (True, None)
        if tail_name(kw.get("nargs")) == "REMAINDER":
            set_field(arg, "passthrough", True, "native")
            nargs_ok, nargs = True, "*"
        if not nargs_ok:
            self.dyn.update({"arity", "repeatable", "value_optional"})
        elif nargs in ("*", "+") or (isinstance(nargs, int) and nargs > 1) or action == "append":
            set_field(arg, "repeatable", True, "native")
        if nargs_ok:
            bounds = {"?": (0, 1), "*": (0, None), "+": (1, None)}.get(
                nargs, (nargs, nargs) if isinstance(nargs, int) else (1, 1)
            )
            arity = {"min": bounds[0]} | ({"max": bounds[1]} if bounds[1] is not None else {})
            set_field(arg, "arity", arity, "native")
            if nargs == "?" and is_flag:
                set_field(arg, "value_optional", True, "native")
            if not is_flag and (nargs in (None, "+") or isinstance(nargs, int)):
                set_field(arg, "required", True, "native")

    def common_fields(self, arg: dict, kw: dict, is_flag: bool) -> None:
        if "choices" in kw:
            ok, choices = literal(kw["choices"])
            if ok and isinstance(choices, list):
                set_field(arg, "choices", [str(c) for c in choices], "native")
            else:
                self.dyn.add("choices")
        if "default" in kw:
            ok, default = literal(kw["default"])
            if ok and default is not None:
                values = default if isinstance(default, list) else [default]
                set_field(
                    arg,
                    "default_values",
                    [str(v).lower() if isinstance(v, bool) else str(v) for v in values],
                    "native",
                )
            elif not ok:
                self.dyn.add("default_values")
        if "required" in kw and is_flag:
            ok, required = literal(kw["required"])
            if ok and required:
                set_field(arg, "required", True, "native")
            elif not ok:
                self.dyn.add("required")
        if tail_name(kw.get("help")) == "SUPPRESS" or literal(kw.get("help")) == (
            True,
            "==SUPPRESS==",
        ):
            set_field(arg, "hidden", True, "native")
        elif "help" in kw:
            ok, text = literal(kw["help"])
            if ok and isinstance(text, str):
                set_field(arg, "help", text, "native")
            else:
                self.dyn.add("help")
        if literal(kw.get("deprecated")) == (True, True):
            set_field(arg, "deprecated", True, "native")


def strip_field(node: dict, name: str) -> None:
    node.pop(name, None)
    node.get("provenance", {}).pop(name, None)
    for arg in node["args"]:
        arg.pop(name, None)
        arg.get("provenance", {}).pop(name, None)
    for child in node["commands"]:
        strip_field(child, name)


def ast_walk(path: pathlib.Path, tool: str) -> tuple[dict, int, int, None]:
    try:
        tree = ast.parse(path.read_bytes(), filename=str(path))
    except (OSError, SyntaxError, ValueError) as err:
        raise Usage(f"{display_path(path)}: cannot parse: {err}", "invalid_input") from None
    walker = AstWalk(tree, path.resolve().parent)
    walker.visit(tree)
    walker.unfollowed_helpers()
    if walker.root is None:
        raise Usage(
            f"{display_path(path)}: no ArgumentParser(...) assignment found "
            "(hand-rolled argv parsing is not read)",
            "invalid_input",
        )
    for members in walker.exclusive:
        for arg in members:
            others = [m["id"] for m in members if m is not arg]
            if others:
                set_field(arg, "conflicts", others, "native")
    root = walker.root["cmd"]
    recovered = [f for f in AST_RECOVERED if f not in walker.dyn]
    lost = AST_LOST + sorted(walker.dyn & set(AST_RECOVERED))
    for name in walker.dyn:
        strip_field(root, name)
    count = 0
    stack = [root]
    while stack:
        count += 1
        stack += stack.pop()["commands"]
    extractor = {
        "kind": "argparse_ast", "framework": "argparse", "node_count": count,
        "recovered_fields": recovered, "lost_fields": lost,
        "suspect": suspect({"f1": 0, "f2": walker.dropped, "f3": 0}, 0, 0, 0),
        "crosscheck": {"kind": "none"},
    }  # fmt: skip
    dump = {"schema_version": 1, "tool": tool, "extractor": extractor, "root": root}
    return dump, walker.dropped, walker.accepted + walker.dropped, None


# --------------------------------------------------------------------- writer


def check_provenance(dump: dict) -> list[str]:
    """FAM-GATE-25 writer check: provenance on every field, no lost field in any object."""
    lost = set(dump["extractor"]["lost_fields"])
    errors: list[str] = []
    stack = [dump["root"]]
    while stack:
        node = stack.pop()
        stack += node["commands"]
        for obj in [node, *node["args"]]:
            keys = set(obj) - NO_PROVENANCE
            prov = set(obj.get("provenance", {}))
            where = "/".join(node["path"]) or "root"
            errors += [f"{where}: {k} has no provenance" for k in sorted(keys - prov)]
            errors += [f"{where}: provenance names absent {k}" for k in sorted(prov - keys)]
            errors += [f"{where}: lost field {k} present" for k in sorted(keys & lost)]
    return errors


def read_retirements(path: pathlib.Path, schema: dict) -> list[dict]:
    raw = read_toml(path)
    if raw.get("schema_version") != 1 or set(raw) - {"schema_version", "retirement"}:
        raise Usage(
            f"{display_path(path)}: expected schema_version = 1 and [[retirement]] rows",
            "invalid_input",
        )
    rows = raw.get("retirement", [])
    for index, row in enumerate(rows):
        errors = validate(row, schema["$defs"]["retirement"], schema)
        if errors:
            raise Usage(f"{display_path(path)}: retirement[{index}]: {errors[0]}", "invalid_input")
    return rows


def render(dump: dict) -> bytes:
    text = json.dumps(dump, ensure_ascii=False, indent=2)
    if len(text.encode("utf-8")) > 65536:
        text = json.dumps(dump, ensure_ascii=False, separators=(",", ":"))
    return (text + "\n").encode("utf-8")


def finish(
    dump: dict, ratio: tuple[int, int], seconds: float | None, opts: argparse.Namespace
) -> int:
    if opts.retirements:
        schema = read_json(pathlib.Path(__file__).with_name("surface.schema.json"))
        rows = read_retirements(opts.retirements, schema)
        if rows:
            dump["retirements"] = rows
    if opts.tool_version:
        dump["tool_version"] = opts.tool_version
        dump["provenance"] = {"tool_version": "caller"}
    schema = read_json(pathlib.Path(__file__).with_name("surface.schema.json"))
    problems = check_provenance(dump) + validate(dump, schema, schema)
    if problems:
        raise Usage("builder defect, dump not written: " + "; ".join(problems[:5]), "internal")
    data = render(dump)
    if str(opts.output) == "-":
        sys.stdout.buffer.write(data)
        sys.stdout.buffer.flush()
    else:
        try:
            opts.output.write_bytes(data)
        except OSError as err:
            raise Usage(f"{display_path(opts.output)}: cannot write: {err.strerror}") from None
    # The timing goes to stderr only: a dump of one binary is byte-identical from run to run.
    sys.stderr.write("fidelity: " + fidelity_line(dump, seconds=seconds) + "\n")
    dropped, candidates = ratio
    incomplete = bool(dump["extractor"].get("capped")) or (
        candidates and dropped / candidates > DROP_LIMIT
    )
    return EXIT_FINDINGS if incomplete else EXIT_CLEAN


def parse_timeout(text: str) -> float:
    m = DURATION_RE.match(text)
    if not m:
        raise Usage(f"--timeout {text!r}: use <n>ms, <n>s or <n>m (a bare number is refused)")
    return int(m.group(1)) * {"ms": 0.001, "s": 1, "m": 60}[m.group(2)]


def build_parser() -> Parser:
    parser = Parser(prog="surface_dump.py", description=__doc__.split("\n\n", 1)[0])
    parser.add_argument("--extractor", choices=("help", "argparse-ast"), help="extraction route")
    parser.add_argument(
        "--layout", choices=("auto", "clap", "argparse", "cobra", "generic"), default="auto"
    )
    parser.add_argument("--help-flag", default="--help", metavar="FLAG", help="default --help")
    parser.add_argument("--max-nodes", type=int, default=400, metavar="N", help="1 to 10000")
    parser.add_argument("--timeout", default="10s", metavar="DURATION", help="per invocation")
    parser.add_argument("--vocabulary", type=pathlib.Path, metavar="PATH", help="map value types")
    parser.add_argument("--retirements", type=pathlib.Path, metavar="PATH", help="retirements.toml")
    parser.add_argument("--tool", metavar="NAME", help="the dump's tool name")
    parser.add_argument(
        "--tool-version", metavar="X.Y.Z", help="the release being read, recorded as tool_version"
    )
    parser.add_argument(
        "-o", "--output", type=pathlib.Path, default=pathlib.Path("-"), metavar="PATH"
    )
    parser.add_argument("--self-test", action="store_true", help="run over bundled fixtures")
    parser.add_argument(
        "operands", nargs="*", metavar="BIN_OR_FILE", help="FILE.py, or BIN [ARG...] after --"
    )
    return parser


def main(argv: list[str]) -> int:
    opts = build_parser().parse_args(argv)
    if opts.self_test:
        return self_test()
    if not opts.extractor:
        raise Usage("--extractor help|argparse-ast is required")
    if not 1 <= opts.max_nodes <= 10000:
        raise Usage("--max-nodes must be 1 to 10000")
    if not re.match(r"^--?[A-Za-z][A-Za-z0-9-]*$", opts.help_flag):
        raise Usage(f"--help-flag {opts.help_flag!r} is not a flag")
    opts.timeout = parse_timeout(opts.timeout)
    if opts.tool_version is not None and not VERSION_RE.match(opts.tool_version):
        raise Usage(
            f"--tool-version {opts.tool_version!r}: use X.Y.Z, optionally with -pre or +build"
        )
    vocabulary = load_vocabulary(opts.vocabulary)
    if opts.extractor == "argparse-ast":
        if len(opts.operands) != 1:
            raise Usage("--extractor argparse-ast takes exactly one FILE.py")
        path = pathlib.Path(opts.operands[0])
        tool = opts.tool or path.stem
        dump, dropped, candidates, seconds = ast_walk(path, tool)
    else:
        if not opts.operands:
            raise Usage("--extractor help needs the binary after --")
        tool = opts.tool or pathlib.Path(opts.operands[0]).stem
        dump, dropped, candidates, seconds = help_walk(opts, vocabulary, tool)
    return finish(dump, (dropped, candidates), seconds, opts)


# ------------------------------------------------------------------ self-test


def pointer(doc: object, ptr: str) -> object:
    for part in [p.replace("~1", "/").replace("~0", "~") for p in ptr.split("/")[1:]]:
        doc = doc[int(part)] if isinstance(doc, list) else doc[part]
    return doc


def expand_argv(argv: list[str], case: pathlib.Path) -> list[str]:
    out: list[str] = []
    for item in argv:
        out += [sys.executable, "-I", "-c", STUB_CLI, str(case)] if item == "{stub}" else [item]
    return out


def run_case(case: pathlib.Path, script: pathlib.Path) -> list[str]:
    """Run one fixture directory; return the differences, empty when it passed."""
    spec = read_toml(case / "case.toml")
    env = {"PATH": os.environ.get("PATH", ""), "NO_COLOR": "1"}
    if os.name == "nt":
        env["SYSTEMROOT"] = os.environ.get("SYSTEMROOT", "")
    cmd = [sys.executable, "-I", str(script), *expand_argv(spec["argv"], case)]
    proc = subprocess.run(  # noqa: S603
        cmd,
        capture_output=True,
        stdin=subprocess.DEVNULL,
        env=env,
        cwd=case,
        check=False,
        timeout=120,
    )
    errors: list[str] = []
    stderr = proc.stderr.decode("utf-8", "replace")
    if proc.returncode != spec["exit_code"]:
        errors.append(f"exit {proc.returncode}, expected {spec['exit_code']}")
    errors += [f"stderr lacks {s!r}" for s in spec.get("stderr_contains", []) if s not in stderr]
    if spec["exit_code"] == 2:
        return errors + (["stdout not empty"] if proc.stdout else [])
    if not re.match(
        r"^fidelity: .* \| walked .* \| recovers=.* \| lost=.* \| suspect .* \| crosscheck=", stderr
    ):
        errors.append("stderr is not the fidelity line")
    if stderr.count("\n") != 1:
        errors.append("stderr is not exactly one line")
    try:
        dump = strict_loads(proc.stdout)
        schema = read_json(script.with_name("surface.schema.json"))
        errors += [f"schema: {e}" for e in validate(dump, schema, schema)[:3]]
        errors += [f"provenance: {e}" for e in check_provenance(dump)[:3]]
        for ptr, want in spec.get("expect", {}).items():
            got = pointer(dump, ptr)
            if got != want:
                errors.append(f"{ptr} is {got!r}, expected {want!r}")
        lost = dump["extractor"]["lost_fields"]
        errors += [f"{f} not in lost_fields" for f in spec.get("lost", []) if f not in lost]
        for ptr in spec.get("absent", []):
            try:
                pointer(dump, ptr)
                errors.append(f"{ptr} is present")
            except (KeyError, IndexError):
                pass
    except (StrictJSONError, KeyError, IndexError) as err:
        errors.append(f"dump unreadable: {err}")
    return errors


def writer_defects() -> list[str]:
    """FAM-GATE-25 writer check on planted dumps: a missing provenance entry and a lost field."""
    base = {"extractor": {"lost_fields": ["help"]}, "root": {"path": [], "commands": []}}
    missing = {**base, "root": {**base["root"], "args": [{"id": "a", "long": "--a"}]}}
    lost = {
        **base,
        "root": {
            **base["root"],
            "args": [{"id": "a", "help": "x", "provenance": {"help": "help"}}],
        },
    }
    clean = {
        **base,
        "root": {
            **base["root"],
            "args": [{"id": "a", "long": "--a", "provenance": {"long": "help"}}],
        },
    }
    wrong = []
    if not check_provenance(missing):
        wrong.append("writer check passed an arg with no provenance")
    if not check_provenance(lost):
        wrong.append("writer check passed a lost field present")
    if check_provenance(clean):
        wrong.append("writer check flagged a clean arg")
    return wrong


def walk_defects(script: pathlib.Path) -> list[str]:
    """A relative BIN must work, and two dumps of one binary must be byte-identical."""
    if os.name == "nt":  # shortcut: a shebang wrapper cannot run here; the stub cases cover it
        return []
    help_text = "usage: tool [-h]\n\ndemo tool\n\noptions:\n  -h, --help  show this help\n"
    wrong: list[str] = []
    with tempfile.TemporaryDirectory() as tmp:
        wrapper = pathlib.Path(tmp) / "tool"
        wrapper.write_text(f"#!{sys.executable}\nprint({help_text!r}, end='')\n", encoding="utf-8")
        wrapper.chmod(0o755)
        argv = [sys.executable, "-I", str(script), "--extractor", "help", "--", "./tool"]
        runs = [
            subprocess.run(  # noqa: S603 - this script under sys.executable
                argv, capture_output=True, stdin=subprocess.DEVNULL, cwd=tmp, check=False
            )
            for _ in range(2)
        ]
    if runs[0].returncode != 0:
        wrong.append(f"relative BIN ./tool: exit {runs[0].returncode}: {runs[0].stderr[-200:]!r}")
    elif runs[0].stdout != runs[1].stdout:
        wrong.append("two dumps of one binary differ")
    elif b"elapsed" in runs[0].stdout:
        wrong.append("the dump carries a timing field")
    return wrong


def self_test() -> int:
    script = pathlib.Path(__file__).resolve()
    root = materialize_fixtures("surface_dump")
    if not root.is_dir():
        raise Usage(f"{display_path(root)}: no fixtures", "invalid_input")
    cases = sorted(d for d in root.iterdir() if d.is_dir())
    if not cases:
        raise Usage(f"{display_path(root)}: no fixture directories", "invalid_input")
    failed = passed = 0
    for case in cases:
        errors = run_case(case, script)
        passed += not errors
        if errors:
            failed += 1
            sys.stdout.write(f"FAIL {case.name}: {'; '.join(errors)}\n")
    names = {c.name for c in cases}
    uncovered = [
        r for r in DECIDES if f"{r.lower()}-red" not in names or f"{r.lower()}-green" not in names
    ]
    for problem in writer_defects() + walk_defects(script):
        failed += 1
        sys.stdout.write(f"FAIL writer: {problem}\n")
    for rule in uncovered:
        sys.stdout.write(f"FAIL coverage: {rule} lacks a red case or a green twin\n")
    sys.stdout.write(
        f"self-test: {passed} cases passed, "
        f"{len(DECIDES) - len(uncovered)} of {len(DECIDES)} rules covered\n"
    )
    return EXIT_FINDINGS if failed or uncovered else EXIT_CLEAN


if __name__ == "__main__":
    sys.exit(run(main, sys.argv[1:], "surface_dump.py"))
