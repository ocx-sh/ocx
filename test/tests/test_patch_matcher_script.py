# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for the Starlark matcher kind of `patch.v2` rule sets.

Design record: ``.claude/artifacts/adr_patch_config_v2.md`` (7.3, 7.4.3 to 7.4.5,
7.6, 9.7, 15.6).

Written ahead of the implementation: every assertion follows the ADR. Script
failures are cannot-evaluate marks (``script_error``, ``script_budget``,
``script_return``); under ``strict`` each is ``patch_rule_script_failed`` (65),
under ``required`` the rule is skipped with a warning.
"""

from __future__ import annotations

import json
import tomllib
from itertools import count
from pathlib import Path

import pytest

from src import chains, documents
from src.documents import condition, rule, rule_set
from src.helpers import make_package
from src.registry import (
    fetch_manifest_digest,
    fetch_manifest_from_registry,
    get_blob,
)
from src.runner import OcxRunner, PackageInfo

pytestmark = pytest.mark.command("patch_push", "patch_sync", "patch_why", "patch_test")

VERSION = documents.VERSION_ANNOTATION
SCRIPT = "s.star"

# ---------------------------------------------------------------------------
# Private helpers (promote into test/src when a second module needs them)
# ---------------------------------------------------------------------------


class Rig:
    """Companions, bases and one rule-set repository under a unique prefix."""

    def __init__(self, ocx: OcxRunner, prefix: str, rules, tmp_path: Path) -> None:
        self.ocx = ocx
        self.prefix = prefix
        self.rules = rules
        self.tmp = tmp_path
        self._n = count()

    def companion(self, name: str) -> str:
        """An env-only companion whose public variable is `CMP_<NAME>`; returns its reference."""
        repo = f"{self.prefix}_c_{name}"
        make_package(
            self.ocx,
            repo,
            "1.0.0",
            self.tmp,
            bins=[],
            env=[
                {
                    "key": f"CMP_{name.upper()}",
                    "type": "constant",
                    "value": "on",
                    "visibility": "public",
                }
            ],
            cascade=False,
            platform="any",
        )
        return f"{self.ocx.registry}/{repo}:1.0.0"

    def base(self, tag: str = "17.0.9") -> PackageInfo:
        repo = f"{self.prefix}_b{next(self._n)}"
        pkg = make_package(self.ocx, repo, tag, self.tmp, cascade=False)
        self.ocx.plain("package", "install", pkg.short)
        return pkg

    def use(self) -> None:
        chains.write_facts(self.ocx, {}, [self.rules.ref()])

    def env_keys(self, base: PackageInfo) -> set[str]:
        result = self.ocx.run("package", "env", base.short)
        return {e["key"] for e in json.loads(result.stdout)["items"]}

    def why(self, base: PackageInfo) -> dict:
        return self.ocx.json("patch", "why", base.short)

    def push(self, toml: str, source: str | None = None, *, check: bool = True):
        scripts = {SCRIPT: source} if source is not None else None
        return documents.push_rule_set(
            self.ocx,
            self.rules.ref(),
            toml,
            self.rules.directory,
            scripts=scripts,
            check=check,
        )

    def script_rule(self, companion: str, mode: str | None = None) -> str:
        return rule_set(
            rule(
                "scripted",
                [companion],
                [condition(None, "script", script=SCRIPT)],
                mode=mode,
            )
        )


@pytest.fixture()
def rig(ocx: OcxRunner, unique_repo: str, rule_set_repo, tmp_path: Path) -> Rig:
    return Rig(ocx, unique_repo, rule_set_repo, tmp_path)


def error_of(result) -> dict:
    return json.loads(result.stdout)["error"]


def rule_named(report: dict, name: str) -> dict:
    for source in report["rule_sets"]:
        for entry in source["rules"]:
            if entry["name"] == name:
                return entry
    raise AssertionError(f"no rule {name!r} in {report['rule_sets']}")


def has_tag(rig: Rig, tag: str = "1.0.0") -> bool:
    try:
        fetch_manifest_digest(rig.ocx.registry, rig.rules.repo, tag)
    except RuntimeError:
        return False
    return True


def published_document(rig: Rig) -> dict:
    manifest = fetch_manifest_from_registry(rig.ocx.registry, rig.rules.repo, "1.0.0")
    blob = get_blob(rig.ocx.registry, rig.rules.repo, manifest["config"]["digest"])
    return tomllib.loads(blob.decode())


VERSION_SCRIPT = f"""\
def match(ctx):
    return match_version(
        ctx.package.annotations.get("{VERSION}"), ["17", ">=21 <25"]
    )
"""

# Source, expected mark. Each one is cannot-evaluate, never a match (ADR 7.4.3).
FAILING_SCRIPTS = [
    pytest.param('def match(ctx):\n    fail("boom")\n', "script_error", id="fail-call"),
    pytest.param(
        "def match(ctx):\n    return True\n", "script_return", id="bool-return"
    ),
    pytest.param(
        "def match(ctx):\n    return ctx.package.nothing\n",
        "script_error",
        id="unknown-ctx-attribute",
    ),
    pytest.param(
        "def match(ctx):\n"
        "    n = 0\n"
        "    for i in range(1000000):\n"
        "        for j in range(1000000):\n"
        "            n += 1\n"
        "    return yes()\n",
        "script_budget",
        id="tick-budget",
    ),
    pytest.param(
        "def deep(n):\n    return deep(n + 1)\n\n"
        "def match(ctx):\n    return yes() if deep(0) else no()\n",
        "script_budget",
        id="callstack-budget",
    ),
]


# ---------------------------------------------------------------------------
# Matching end to end (ADR 7.6, 15.6 A)
# ---------------------------------------------------------------------------


def test_patch_script_rule_applies_companion(rig: Rig) -> None:
    companion = rig.companion("a")
    rig.push(rig.script_rule(companion), VERSION_SCRIPT)
    hit = rig.base("17.0.9")
    miss = rig.base("19.0.1")
    rig.use()
    rig.ocx.plain("patch", "sync")

    assert "CMP_A" in rig.env_keys(hit)
    assert "CMP_A" not in rig.env_keys(miss)
    assert rule_named(rig.why(hit), "scripted")["status"] == "matched"
    no_entry = rule_named(rig.why(miss), "scripted")
    assert no_entry["status"] == "not_matched"
    assert no_entry["message"], "the builtin's reason reaches `patch why`"


def test_script_and_declared_rule_agree_end_to_end(rig: Rig) -> None:
    declared_c, script_c = rig.companion("decl"), rig.companion("scr")
    rig.push(
        rule_set(
            rule(
                "declared",
                [declared_c],
                [condition(f"annotation:{VERSION}", "version", ["17", ">=21 <25"])],
            ),
            rule(
                "scripted",
                [script_c],
                [condition(None, "script", script=SCRIPT)],
            ),
        ),
        VERSION_SCRIPT,
    )
    bases = [rig.base(tag) for tag in ("17.0.9", "21.0.1", "8.0.412", "25.0.0")]
    rig.use()
    rig.ocx.plain("patch", "sync")

    for base in bases:
        declared = rule_named(rig.why(base), "declared")
        scripted = rule_named(rig.why(base), "scripted")
        assert scripted["status"] == declared["status"], base.short
        if declared["status"] == "matched":
            # A declarative rule that holds says so generically; the script's own `yes` reason is shown.
            assert "is admitted by" in scripted["message"], base.short
        else:
            assert scripted["message"] == declared["message"], (
                "match_version calls the declarative matcher: same reason"
            )
        keys = rig.env_keys(base)
        assert ("CMP_DECL" in keys) == ("CMP_SCR" in keys), base.short


# ---------------------------------------------------------------------------
# Push: inlining and publish-time refusals (ADR 7.3.2, 7.6)
# ---------------------------------------------------------------------------


def test_patch_push_inlines_script_source(rig: Rig) -> None:
    companion = rig.companion("a")

    rig.push(rig.script_rule(companion), VERSION_SCRIPT)

    published = published_document(rig)
    matcher = published["rule"][0]["when"][0]
    assert matcher["script"] == SCRIPT, "the file name stays as the display name"
    assert matcher["script_source"] == VERSION_SCRIPT


@pytest.mark.parametrize(
    ("source", "needle"),
    [
        pytest.param(
            'load("other.star", "x")\n\ndef match(ctx):\n    return yes()\n',
            "s.star",
            id="load-statement",
        ),
        pytest.param("def match(ctx):\n    return yes(\n", "s.star", id="syntax-error"),
        pytest.param("def other(ctx):\n    return yes()\n", "match", id="no-match"),
        pytest.param(
            "def match(ctx, extra):\n    return yes()\n", "match", id="wrong-arity"
        ),
    ],
)
def test_patch_push_refuses_uncompilable_script(
    rig: Rig, source: str, needle: str
) -> None:
    companion = rig.companion("a")

    result = rig.push(rig.script_rule(companion), source, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "rule_set_invalid"
    assert needle in result.stdout + result.stderr, "the error names the file or entry"
    assert not has_tag(rig), "a refused push writes nothing"


def test_patch_push_compile_error_never_echoes_script_bytes(rig: Rig) -> None:
    companion = rig.companion("a")
    secret = "SECRET-TOKEN-0123456789"
    source = f'def match(ctx):\n    x = "{secret}" +\n    return yes()\n'

    result = rig.push(rig.script_rule(companion), source, check=False)

    assert result.returncode == 65
    assert secret not in result.stdout + result.stderr


def test_patch_push_oversize_script_refused(rig: Rig) -> None:
    companion = rig.companion("a")
    padding = "# " + "x" * (16 * 1024) + "\n"
    source = padding + "def match(ctx):\n    return yes()\n"
    assert len(source.encode()) > 16 * 1024

    result = rig.push(rig.script_rule(companion), source, check=False)

    assert result.returncode == 65
    assert error_of(result)["detail"] == "rule_set_invalid"
    assert not has_tag(rig)


def test_patch_push_script_at_the_cap_is_accepted(rig: Rig) -> None:
    companion = rig.companion("a")
    body = "def match(ctx):\n    return yes()\n"
    source = "#" + "x" * (16 * 1024 - len(body) - 2) + "\n" + body
    assert len(source.encode()) == 16 * 1024

    rig.push(rig.script_rule(companion), source)

    assert has_tag(rig)


@pytest.mark.parametrize("name", ["../s.star", "sub/s.star", "a\\s.star"])
def test_patch_push_script_name_with_path_refused(rig: Rig, name: str) -> None:
    companion = rig.companion("a")
    toml = rule_set(
        rule("scripted", [companion], [condition(None, "script", script=name)])
    )

    result = rig.push(toml, check=False)

    assert result.returncode == 65
    assert not has_tag(rig)


def test_patch_push_script_symlink_refused(rig: Rig, tmp_path: Path) -> None:
    companion = rig.companion("a")
    target = tmp_path / "elsewhere.star"
    target.write_text("def match(ctx):\n    return yes()\n")
    link = rig.rules.directory / SCRIPT
    link.symlink_to(target)

    result = rig.push(rig.script_rule(companion), check=False)

    assert result.returncode == 65
    assert not has_tag(rig)


# ---------------------------------------------------------------------------
# Failure modes under each `mode` (ADR 7.4.3, 7.4.5, 9.7)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(("source", "mark"), FAILING_SCRIPTS)
def test_strict_script_failure_fails_command_65(
    rig: Rig, source: str, mark: str
) -> None:
    companion = rig.companion("a")
    rig.push(rig.script_rule(companion, "strict"), source)
    base = rig.base()
    rig.use()

    result = rig.ocx.run("package", "env", base.short, check=False)

    assert result.returncode == 65
    error = error_of(result)
    assert error["detail"] == "patch_rule_script_failed"
    assert "scripted" in json.dumps(error), "the failing rule is named"


def test_script_budget_exhaustion_is_cannot_evaluate_under_required(rig: Rig) -> None:
    companion = rig.companion("a")
    source = FAILING_SCRIPTS[3].values[0]
    rig.push(rig.script_rule(companion), source)
    base = rig.base()
    rig.use()

    result = rig.ocx.run("package", "env", base.short)

    assert "CMP_A" not in {e["key"] for e in json.loads(result.stdout)["items"]}
    assert "scripted" in result.stderr, "one warning naming the rule"
    entry = rule_named(rig.why(base), "scripted")
    assert (entry["status"], entry["detail"]) == ("cannot_evaluate", "script_budget")


@pytest.mark.parametrize(("source", "mark"), FAILING_SCRIPTS)
def test_required_script_failure_skips_rule_and_shows_mark(
    rig: Rig, source: str, mark: str
) -> None:
    companion = rig.companion("a")
    rig.push(rig.script_rule(companion), source)
    base = rig.base()
    rig.use()

    assert "CMP_A" not in rig.env_keys(base)
    entry = rule_named(rig.why(base), "scripted")
    assert (entry["status"], entry["detail"]) == ("cannot_evaluate", mark)


@pytest.mark.parametrize(("source", "mark"), FAILING_SCRIPTS[:2])
def test_optional_script_failure_skips_silently_and_shows_mark(
    rig: Rig, source: str, mark: str
) -> None:
    companion = rig.companion("a")
    rig.push(rig.script_rule(companion, "optional"), source)
    base = rig.base()
    rig.use()

    result = rig.ocx.run("package", "env", base.short)

    assert "scripted" not in result.stderr
    assert "CMP_A" not in {e["key"] for e in json.loads(result.stdout)["items"]}
    assert rule_named(rig.why(base), "scripted")["detail"] == mark


def test_sync_never_runs_a_script(rig: Rig) -> None:
    """Sync counts a script matcher as yes and runs none: a strict failing script cannot block it (ADR 7.4.6)."""
    companion = rig.companion("a")
    rig.push(rig.script_rule(companion, "strict"), FAILING_SCRIPTS[0].values[0])
    rig.use()

    result = rig.ocx.run("patch", "sync", check=False)

    assert result.returncode == 0, result.stderr


# ---------------------------------------------------------------------------
# Reasons (ADR 7.4.2, 7.6)
# ---------------------------------------------------------------------------


def test_script_reason_is_escaped_in_patch_why(rig: Rig) -> None:
    companion = rig.companion("a")
    source = 'def match(ctx):\n    return no("\\x1b[31mred\\x07 bell\\x00")\n'
    rig.push(rig.script_rule(companion), source)
    base = rig.base()
    rig.use()

    entry = rule_named(rig.why(base), "scripted")
    text = ocx_text(rig, base)

    assert entry["status"] == "not_matched"
    assert "red" in entry["message"]
    for raw in ("\x1b", "\x07", "\x00"):
        assert raw not in entry["message"], "control bytes are escaped in the JSON field"
        assert raw not in text, "and in the human rendering"


def ocx_text(rig: Rig, base: PackageInfo) -> str:
    result = rig.ocx.plain("patch", "why", base.short)
    return result.stdout + result.stderr


def test_script_reason_is_capped_at_256_bytes(rig: Rig) -> None:
    companion = rig.companion("a")
    source = 'def match(ctx):\n    return no("r" * 5000)\n'
    rig.push(rig.script_rule(companion), source)
    base = rig.base()
    rig.use()

    entry = rule_named(rig.why(base), "scripted")

    assert entry["status"] == "not_matched"
    assert 0 < len(entry["message"].encode()) <= 256


# ---------------------------------------------------------------------------
# What `patch test` tells the author of a broken script
# ---------------------------------------------------------------------------


def patch_test_rules(rig: Rig, script: str):
    """Authors `scripted` and its script beside each other, then runs `patch test --rules` on a base."""
    companion = rig.companion("a")
    base = rig.base()
    documents.write_document(rig.tmp, SCRIPT, script)
    file = documents.write_document(
        rig.tmp, "authored.toml", rig.script_rule(companion)
    )
    return rig.ocx.run("patch", "test", "--rules", str(file), base.fq, check=False)


def test_patch_test_failing_script_shows_its_message_and_line(rig: Rig) -> None:
    result = patch_test_rules(rig, 'def match(ctx):\n    fail("boom")\n')

    output = result.stdout + result.stderr
    assert "boom" in output, output
    assert "s.star:2" in output or "line 2" in output, output


def test_patch_test_print_names_the_undefined_global(rig: Rig) -> None:
    result = patch_test_rules(
        rig, 'def match(ctx):\n    print("hello")\n    return yes("x")\n'
    )

    output = result.stdout + result.stderr
    assert "print" in output, output


def test_patch_test_matched_script_reports_its_own_reason(rig: Rig) -> None:
    companion = rig.companion("a")
    base = rig.base()
    documents.write_document(
        rig.tmp, SCRIPT, 'def match(ctx):\n    return yes("jdk seventeen line")\n'
    )
    file = documents.write_document(
        rig.tmp, "authored.toml", rig.script_rule(companion)
    )

    report = rig.ocx.json("patch", "test", "--rules", str(file), base.fq)

    assert "jdk seventeen line" in rule_named_in(report, "scripted")["message"]


def rule_named_in(report: dict, name: str) -> dict:
    return next(entry for entry in report["rules"] if entry["name"] == name)
