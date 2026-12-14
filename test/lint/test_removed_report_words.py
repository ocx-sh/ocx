# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""No quoted or backticked removed report word survives in the docs, tests and rules.

A word that sat in the 0.6.8 reports baseline and is gone from the current ``reports.json``
(a property, an ``enum``, ``x-ocx-enum`` or ``const`` string) must not be quoted in the swept
trees, or a reader is told a key the report no longer has. Only words with ``_`` or ``.`` are
read; a bare word is too generic to search. ``EXEMPT`` is shrink-only: a word kept for another
meaning, or named in a negative assert, with a reason per path.
"""

from __future__ import annotations

import json
import re
import subprocess
from pathlib import Path

from src.helpers import PROJECT_ROOT

BASELINE = PROJECT_ROOT / "crates/ocx_schema/contract/baseline/reports.json"
CURRENT = PROJECT_ROOT / "crates/ocx_schema/tests/golden/reports.json"

# The floor of 25 holds the `properties` branch of `_words` (25 words of its own). The
# `enum`, `x-ocx-enum` and `const` branches add 6 words, each of which another branch
# also yields, so today's data cannot floor any one of them alone.
MIN_WORDS = 25
MIN_FILES = 900

_TREES = (
    "test",
    "website/src/content/docs",
    "scripts",
    ".claude/rules",
    "AGENTS.md",
    "README.md",
)
_SKIP_PREFIXES = (
    "test/lint/test_removed_report_words.py",
    "test/lint/test_deprecated_spellings.py",
    "website/src/content/docs/reference/command-line/",
    "website/src/content/docs/reference/environment.md",
    "website/src/content/docs/changelog.md",
)

EXEMPT: dict[str, dict[str, str]] = {
    "aliases_written": {
        "test/lint/test_stale_report_spellings.py": "sample line: stale text the sweep must flag",
    },
    "bundle_digest": {
        "test/lint/test_stale_report_spellings.py": "sample line: stale text the sweep must flag",
        "test/tests/test_sign.py": "negative assert: the key must be absent",
    },
    "config_path": {
        "test/tests/test_env_received_policy.py": "another meaning: an exec-state field",
        "test/tests/test_exec_forwarding.py": "another meaning: an exec-state field",
        "test/tests/test_hardening_input.py": "another meaning: an exec-state field",
        "test/tests/test_shell_reconcile_edge_cases.py": "another meaning: an exec-state field",
        "test/tests/test_shell_state_report.py": "another meaning: an exec-state field",
    },
    "dry_run": {
        ".claude/rules/subsystem-interface-contract.md": "another meaning: the word is not a report key here",
        ".claude/rules/subsystem-package-manager.md": "another meaning: the word is not a report key here",
        ".claude/rules/workflow-release.md": "another meaning: the word is not a report key here",
        "test/tests/test_package_cascade.py": "negative assert: the key must be absent",
        "test/tests/test_package_prune.py": "negative assert: the key must be absent",
    },
    "not_found": {
        "test/tests/test_config_v2.py": "another meaning: an error or status word",
        "test/tests/test_index_list.py": "another meaning: an error or status word",
        "test/tests/test_managed_config.py": "another meaning: an error or status word",
        "test/tests/test_self_update.py": "another meaning: an error or status word",
        "test/tests/test_sign.py": "another meaning: an error or status word",
        "test/tests/test_verify.py": "another meaning: an error or status word",
        "website/src/content/docs/reference/exit-codes.md": "another meaning: an error or status word",
        "website/src/content/docs/reference/machine-interface.md": "another meaning: an error or status word",
    },
    "pinned_digest": {
        "test/tests/test_inspect.py": "negative assert: the key must be absent",
        "test/tests/test_package_inspect.py": "negative assert: the key must be absent",
        "test/tests/test_package_vendor.py": "negative assert: the key must be absent",
    },
    "reason_kind": {
        "test/lint/test_stale_report_spellings.py": "sample line: stale text the sweep must flag",
    },
    "rekor_log_index": {
        "test/lint/test_stale_report_spellings.py": "sample line: stale text the sweep must flag",
        "test/tests/fixtures/public_leaf/github_actions_leaf.json": "another meaning: a Rekor entry field in a fixture",
    },
    "skipped_reason": {
        "test/tests/test_self_update.py": "negative assert: the key must be absent",
    },
    "subject_digest": {
        "test/src/registry.py": "another meaning: an attestation subject field",
        "test/tests/fixtures/adversarial.py": "another meaning: an attestation subject field",
        "test/tests/fixtures/attestations.py": "another meaning: an attestation subject field",
        "test/tests/fixtures/cosign_matrix.py": "another meaning: an attestation subject field",
        "test/tests/fixtures/golden/generate.py": "another meaning: an attestation subject field",
        "test/tests/fixtures/golden/provenance.json": "another meaning: an attestation subject field",
        "test/tests/test_attest.py": "negative assert: the key must be absent",
        "test/tests/test_push.py": "another meaning: an attestation subject field",
        "test/tests/test_sbom.py": "negative assert: the key must be absent",
        "test/tests/test_sign.py": "negative assert: the key must be absent",
        "test/tests/test_sign_platforms.py": "another meaning: an attestation subject field",
        "test/tests/test_verify.py": "negative assert: the key must be absent",
    },
    "toolchain_home": {
        "test/src/toolchain_fixtures.py": "another meaning: an exec-state or recipe field",
        "test/tests/test_toolchain_render.py": "another meaning: an exec-state or recipe field",
    },
    "with_names": {
        "test/tests/test_hardening_input.py": "another meaning: an exec-state or old-recipe field",
        "test/tests/test_shell_open.py": "another meaning: an exec-state or old-recipe field",
        "test/tests/test_shell_session.py": "another meaning: an exec-state or old-recipe field",
        "test/tests/test_shell_state_report.py": "another meaning: an exec-state or old-recipe field",
    },
}


def _words(path: Path) -> set[str]:
    found: set[str] = set()

    def walk(node: object) -> None:
        if isinstance(node, dict):
            for key, value in node.items():
                if key == "properties" and isinstance(value, dict):
                    found.update(value)
                if key in ("enum", "x-ocx-enum") and isinstance(value, list):
                    found.update(v for v in value if isinstance(v, str))
                if key == "const" and isinstance(value, str):
                    found.add(value)
                walk(value)
        elif isinstance(node, list):
            for item in node:
                walk(item)

    walk(json.loads(path.read_text(encoding="utf-8")))
    return found


def removed_words(baseline: Path = BASELINE) -> list[str]:
    return sorted(w for w in _words(baseline) - _words(CURRENT) if "_" in w or "." in w)


def _files() -> list[str]:
    out = subprocess.run(
        [
            "git",
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            *_TREES,
        ],
        cwd=PROJECT_ROOT,
        capture_output=True,
        check=True,
    ).stdout.decode()
    return [
        p
        for p in out.split("\0")
        if p and not p.startswith(_SKIP_PREFIXES) and (PROJECT_ROOT / p).is_file()
    ]


def _quoted(word: str) -> re.Pattern[str]:
    return re.compile(r"""(["'`])""" + re.escape(word) + r"\1")


def _scan(words: list[str]) -> tuple[dict[str, set[str]], int]:
    patterns = {w: _quoted(w) for w in words}
    hits: dict[str, set[str]] = {w: set() for w in words}
    read = 0
    for rel in _files():
        try:
            text = (PROJECT_ROOT / rel).read_text(encoding="utf-8")
        except UnicodeDecodeError, OSError:
            continue
        read += 1
        for word, pattern in patterns.items():
            if pattern.search(text):
                hits[word].add(rel)
    return hits, read


def test_the_derivation_reads_enough() -> None:
    words = removed_words()
    assert len(words) >= MIN_WORDS, f"derived only {len(words)} removed words"
    _, read = _scan([])
    assert read >= MIN_FILES, f"read only {read} files"


def test_no_removed_report_word_survives_outside_its_exemptions() -> None:
    hits, _ = _scan(removed_words())
    stray = sorted(
        f"{rel}: {word}"
        for word, paths in hits.items()
        for rel in paths
        if rel not in EXEMPT.get(word, {})
    )
    assert not stray, "removed report words quoted outside EXEMPT:\n" + "\n".join(stray)


def test_each_exemption_still_holds_its_word() -> None:
    hits, _ = _scan(sorted(EXEMPT))
    stale = sorted(
        f"{rel}: {word}"
        for word, paths in EXEMPT.items()
        for rel in paths
        if rel not in hits[word]
    )
    assert not stale, "exemptions whose file no longer holds the word:\n" + "\n".join(
        stale
    )
