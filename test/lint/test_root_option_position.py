# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""A root option written after a command that does not declare it exits 64.

``ocx env --format json`` is a usage error; ``ocx --format json env`` runs. Every
``ocx`` invocation in the hand-written docs and the ``///`` and ``//!`` doc comments
of ``ocx_cli`` must put a root option where it parses. Option and command names come
from the committed ``cli.json``; the generated ``reference/command-line/`` is skipped.
"""

from __future__ import annotations

import json
import re
from typing import Any

from src.helpers import PROJECT_ROOT

_CLI_JSON = PROJECT_ROOT / "crates" / "ocx_schema" / "tests" / "golden" / "cli.json"
_DOCS = PROJECT_ROOT / "website" / "src" / "content" / "docs"
_GENERATED = _DOCS / "reference" / "command-line"
_SOURCES = PROJECT_ROOT / "crates" / "ocx_cli" / "src"

# Just under the 2544 invocations measured (docs, plus ocx_cli doc comments); it moves only with the docs.
INVOCATION_FLOOR = 2400

# `ocx` as a word, then whitespace-separated tokens up to the end of the code span or a
# shell operator. `ocx.toml`, `--ocx` and `/ocx` do not match.
_INVOCATION = re.compile(r"(?<![\w./-])ocx((?:[ \t]+[^\s`|;&<>()'\"\\]+)+)")


def _published_root() -> dict[str, Any]:
    root = json.loads(_CLI_JSON.read_text(encoding="utf-8"))["root"]
    assert root["commands"], "cli.json lists no commands, so the sweep has no input"
    assert root["args"], "cli.json lists no root options, so the sweep has no input"
    return root


def _longs(node: dict[str, Any]) -> set[str]:
    return {"--" + a["long"] for a in node["args"] if a.get("long")}


_ROOT = _published_root()
# A global root option parses on either side of the command; only the root-only ones are position-checked.
_ROOT_LONGS = {"--" + a["long"] for a in _ROOT["args"] if a.get("long") and not a.get("global")}
_ROOT_TAKES_VALUE = {
    "--" + a["long"] for a in _ROOT["args"] if a.get("long") and a["value"]["type"] != "switch"
}


def _check(tokens: list[str]) -> tuple[bool, str | None]:
    """Return (counts as an invocation, offending flag or None).

    Only long options are recognised: a short such as `-g` means something else on some commands, so
    a position check on shorts needs the per-command short table and is not attempted.
    """
    i = 0
    while i < len(tokens) and tokens[i].startswith("-"):
        # Leading root options precede the command; skip a separate value token.
        i += 1 + (tokens[i] in _ROOT_TAKES_VALUE)
    node, path = _ROOT, []
    while i < len(tokens):
        child = next((c for c in node["commands"] if c["path"][-1] == tokens[i]), None)
        if child is None:
            break
        node, i = child, i + 1
        path.append(child)
    if not path:
        return False, None
    own = set().union(*(_longs(n) for n in path))
    for tok in tokens[i:]:
        if tok == "--":
            break
        flag = tok.split("=", 1)[0]
        if flag in _ROOT_LONGS and flag not in own:
            return True, flag
    return True, None


def _sweep_text(text: str, rel: str, comments_only: bool, offenders: list[str]) -> int:
    seen = 0
    for lineno, line in enumerate(text.splitlines(), 1):
        if comments_only and not line.lstrip().startswith(("///", "//!")):
            continue
        for m in _INVOCATION.finditer(line):
            counted, flag = _check(m.group(1).split())
            seen += counted
            if flag:
                offenders.append(f"{rel}:{lineno}: `ocx{m.group(1)}` puts root option {flag} after the command")
    return seen


def _sweep() -> tuple[int, list[str]]:
    offenders: list[str] = []
    seen = 0
    for page in sorted([*_DOCS.rglob("*.md"), *_DOCS.rglob("*.mdx")]):
        if _GENERATED in page.parents:
            continue
        seen += _sweep_text(page.read_text(encoding="utf-8"), str(page.relative_to(PROJECT_ROOT)), False, offenders)
    for src in sorted(_SOURCES.rglob("*.rs")):
        seen += _sweep_text(src.read_text(encoding="utf-8"), str(src.relative_to(PROJECT_ROOT)), True, offenders)
    return seen, offenders


def test_root_options_precede_the_command() -> None:
    _, offenders = _sweep()
    assert not offenders, (
        "root options are declared on the root command only; write `ocx --offline package verify ...`, "
        "not `ocx package verify --offline ...`:\n  " + "\n  ".join(offenders)
    )


def test_scan_reads_enough_invocations() -> None:
    """A sweep that read nothing finds nothing, so it must have read the tree."""
    seen, _ = _sweep()
    assert seen >= INVOCATION_FLOOR, f"only {seen} ocx invocations parsed; the reader lost the tree"


def test_a_root_option_before_the_command_is_not_flagged() -> None:
    offenders: list[str] = []
    seen = _sweep_text("Run `ocx --format json env` first.", "planted.md", False, offenders)
    assert seen == 1, "the planted line must count as an invocation, or the green proves nothing"
    assert offenders == []


def test_a_global_root_option_after_the_command_is_not_flagged() -> None:
    offenders: list[str] = []
    seen = _sweep_text("Run `ocx env --format json` first.", "planted.md", False, offenders)
    assert seen == 1, "the planted line must count as an invocation, or the green proves nothing"
    assert offenders == []


def test_a_root_only_option_after_the_command_is_flagged() -> None:
    offenders: list[str] = []
    seen = _sweep_text("Run `ocx about --config c.toml` first.", "planted.md", False, offenders)
    assert seen == 1
    assert len(offenders) == 1 and "--config" in offenders[0], offenders
