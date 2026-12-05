# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The telemetry pages hold no invented example. Structural: reads files, no binary, no network.

The reference sample equals the golden payload, and the right column of its execution-record key
table resolves in the execution-record schema. Every titled `yaml`, `toml`, `sql` or `csv` fence on a
telemetry page is claimed by exactly one test, and every claim names a fence that exists.
A claim is an entry of `FENCE_CLAIMS` in `tests/test_telemetry_docs.py`: `"<page under docs/>::<fence
title>"` to `"<module under test/>::<test function>"`. That function must exist and name the title.
"""

from __future__ import annotations

import ast
import json
import re
from pathlib import Path

import pytest

from src.doc_fences import fence_by_title, fences

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "website" / "src" / "content" / "docs"
REFERENCE = DOCS / "reference" / "telemetry.md"
GOLDEN = ROOT / "crates" / "ocx_telemetry" / "tests" / "golden" / "payload.json"
CLAIMS_MODULE = ROOT / "test" / "tests" / "test_telemetry_docs.py"
TEST_DIR = ROOT / "test"

PRIVACY = DOCS / "explanation" / "telemetry-privacy.mdx"
CARGO_LOCK = ROOT / "Cargo.lock"
ENDPOINT_SOURCES = (
    ROOT / "crates" / "ocx_telemetry" / "src",
    ROOT / "crates" / "ocx_config" / "src" / "telemetry.rs",
    ROOT / "crates" / "ocx_cli" / "src" / "app" / "telemetry.rs",
)
EXECUTION_RECORD_SCHEMA = ROOT / "crates" / "ocx_schema" / "tests" / "golden" / "execution-record.json"

# The TEL-GOV-01 item words, case-insensitive substrings; the page must carry each one.
GOV_ITEMS = (
    "never collected",
    "retention",
    "IP address",
    "DO_NOT_TRACK",
    "reset",
    "crash",
    "update check",
    "schema.version",
    "contact",
    "not legal advice",
    "not sold",
)
# TEL-GOV-02 locator: a compiled-in endpoint constant, a collector-looking URL or a vendor ingest host.
ENDPOINT_PATTERNS = tuple(
    re.compile(pattern)
    for pattern in (
        r"DEFAULT_(OTLP_|TELEMETRY_)?ENDPOINT([^A-Za-z0-9_]|$)",
        r"[A-Za-z_]*(TELEMETRY|ANALYTICS|TRACK|SPARROW|SEGMENT|BEACON)[A-Za-z_]*(URL|ENDPOINT|HOST)[A-Za-z_]*.{0,80}https?://",
        r"https?://[^\" ]*(otel|ingest|telemetry|collector)[^\" ]*",
        r"InstrumentationKey=",
        r"applicationinsights",
        r"dc[.]services[.]visualstudio",
        r"posthog",
        r"sentry[.]io",
    )
)
# Hits the locator drops (a Rust string escapes its quote, hence the backslash): reserved hosts, comment lines and documentation hosts.
ENDPOINT_EXEMPT = tuple(
    re.compile(pattern)
    for pattern in (
        r"[.](example|test|invalid|internal)([:/\\\" ]|$)",
        r"example[.](com|org|net)([:/\\\" ]|$)",
        r"localhost",
        r"127[.]0[.]0[.]1",
        r"\[::1\]",
        r"^\s*(//|#([^[]|$)|[*]|/[*])",
        r"(github[.]com|opentelemetry[.]io|aka[.]ms|docs[.]sentry[.]io)/",
        r"href=",
    )
)
CRASH_REPORTERS = re.compile(r'^name = "[^"]*(sentry|minidump|crashpad|breakpad)[^"]*"$', re.MULTILINE | re.IGNORECASE)

TELEMETRY_PAGES = (
    "guides/telemetry.mdx",
    "guides/telemetry-collector.mdx",
    "guides/telemetry-ci-join.mdx",
    "guides/telemetry-analyze.mdx",
    "explanation/telemetry-privacy.mdx",
    "troubleshooting/telemetry.mdx",
    "reference/telemetry.md",
    "reference/telemetry-settings.md",
)
CLAIMED_LANGUAGES = frozenset({"yaml", "toml", "sql", "csv"})
# Every listed page must exist: a stale entry after a rename reds instead of going unread.
MIN_PAGES_READ = len(TELEMETRY_PAGES)
TELEMETRY_PAGE_GLOBS = ("guides/telemetry*.mdx", "reference/telemetry*.md", "troubleshooting/telemetry*.mdx", "explanation/telemetry*.mdx")
# Cells of the mapping table that are prose, not an execution-record key.
MAPPING_NON_KEYS = frozenset({"repository_url", "sha256:<hex>"})
MIN_MAPPING_KEYS = 10


def sample_fence(text: str) -> str:
    """The body of the first `json` fence under the `{#sample}` heading of the reference page."""
    start = text.index("{#sample}")
    end = text.find("\n## ", start)
    section = text[start : end if end != -1 else len(text)]
    for language, _title, body in fences(section):
        if language == "json":
            return body
    raise AssertionError("no json fence under {#sample}")


def sample_drift(text: str, golden: object) -> str | None:
    """`None` when the sample fence parses to `golden`, else why it does not."""
    try:
        sample = json.loads(sample_fence(text))
    except (ValueError, AssertionError) as error:
        return f"the sample fence is not readable JSON: {error}"
    return None if sample == golden else "the sample fence differs from the golden payload"


def titled_fences(root: Path) -> tuple[set[str], int]:
    """The `"<page>::<title>"` of every titled claimed-language fence on the telemetry pages, and how many pages were read."""
    found: set[str] = set()
    read = 0
    for page in TELEMETRY_PAGES:
        path = root / page
        if not path.is_file():
            continue
        read += 1
        for language, title, _body in fences(path.read_text(encoding="utf-8")):
            if title and language in CLAIMED_LANGUAGES:
                found.add(f"{page}::{title}")
    return found, read


def claims(module: Path) -> dict[str, str]:
    """`FENCE_CLAIMS` read from `module` without importing it; empty when the module or the name is absent."""
    if not module.is_file():
        return {}
    for node in ast.parse(module.read_text(encoding="utf-8")).body:
        target = node.target if isinstance(node, ast.AnnAssign) else node.targets[0] if isinstance(node, ast.Assign) else None
        if isinstance(target, ast.Name) and target.id == "FENCE_CLAIMS" and node.value is not None:
            return ast.literal_eval(node.value)
    return {}


def claim_gaps(found: set[str], claimed: dict[str, str]) -> tuple[list[str], list[str]]:
    """`(unclaimed fences, claims naming no fence)`, both sorted."""
    return sorted(found - claimed.keys()), sorted(claimed.keys() - found)


def missing_tests(claimed: dict[str, str], test_dir: Path) -> list[str]:
    """Claim values naming a module or function that does not exist, or one that never names the fence title, sorted."""
    missing = []
    for key, value in claimed.items():
        module, _, function = value.partition("::")
        title = key.partition("::")[2]
        path = test_dir / module
        defined = (
            {n.name: n for n in ast.parse(path.read_text(encoding="utf-8")).body if isinstance(n, ast.FunctionDef)}
            if path.is_file()
            else {}
        )
        node = defined.get(function)
        if node is None or not any(isinstance(n, ast.Constant) and n.value == title for n in ast.walk(node)):
            missing.append(value)
    return sorted(set(missing))


def missing_gov_items(text: str) -> list[str]:
    """The TEL-GOV-01 item words the page text lacks, in list order."""
    lowered = text.lower()
    return [item for item in GOV_ITEMS if item.lower() not in lowered]


def crash_reporters(lock_text: str) -> list[str]:
    """Lockfile package lines that name a crash-reporting crate."""
    return [m.group(0) for m in CRASH_REPORTERS.finditer(lock_text)]


def endpoint_hits(sources: tuple[Path, ...]) -> tuple[list[str], int]:
    """`(hits, files read)` of the TEL-GOV-02 locator over `sources`, each a file or a directory of `.rs` files."""
    hits: list[str] = []
    read = 0
    for source in sources:
        files = sorted(source.rglob("*.rs")) if source.is_dir() else [source]
        for path in files:
            read += 1
            for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
                if any(p.search(line) for p in ENDPOINT_PATTERNS) and not any(e.search(line) for e in ENDPOINT_EXEMPT):
                    hits.append(f"{path.name}:{number}: {line.strip()}")
    return hits, read


def test_privacy_page_gov_items() -> None:
    text = PRIVACY.read_text(encoding="utf-8")
    assert missing_gov_items(text) == []


def test_the_gov_item_check_reports_each_missing_word() -> None:
    complete = " ".join(GOV_ITEMS)
    assert missing_gov_items(complete) == []
    assert missing_gov_items(complete.replace("retention", "")) == ["retention"]
    assert missing_gov_items("") == list(GOV_ITEMS)


def test_no_crash_reporter() -> None:
    lock = CARGO_LOCK.read_text(encoding="utf-8")
    assert lock.count("[[package]]") > 100, "Cargo.lock looks unread"
    assert crash_reporters(lock) == []


def test_the_crash_reporter_check_finds_one() -> None:
    assert crash_reporters('[[package]]\nname = "sentry-core"\nversion = "0.3"\n') == ['name = "sentry-core"']
    assert crash_reporters('[[package]]\nname = "serde"\n') == []


def test_no_default_endpoint() -> None:
    hits, read = endpoint_hits(ENDPOINT_SOURCES)
    assert read >= 6, f"read {read} source files"
    assert hits == []


def test_the_endpoint_locator_reports_a_constant_and_spares_a_comment(tmp_path: Path) -> None:
    source = tmp_path / "x.rs"
    source.write_text(
        '// const DEFAULT_ENDPOINT: &str = "https://ingest.example.com";\nconst DEFAULT_ENDPOINT: &str = "https://ingest.vendor.io/v1";\n',
        encoding="utf-8",
    )
    hits, read = endpoint_hits((source,))
    assert (len(hits), read) == (1, 1)
    assert hits[0].startswith("x.rs:2:")


def test_sample_matches_golden() -> None:
    golden = json.loads(GOLDEN.read_text(encoding="utf-8"))
    assert golden["records"], "the golden payload holds no records"
    assert sample_drift(REFERENCE.read_text(encoding="utf-8"), golden) is None


def test_a_drifted_sample_is_reported() -> None:
    text = REFERENCE.read_text(encoding="utf-8")
    golden = json.loads(GOLDEN.read_text(encoding="utf-8"))
    assert sample_drift(text, golden) is None, "the unmutated page must be green first"
    drifted = text.replace('"process.exit.code": 79', '"process.exit.code": 80', 1)
    assert drifted != text, "the mutation did not land"
    assert sample_drift(drifted, golden) == "the sample fence differs from the golden payload"
    broken = text.replace('"severity": "INFO"', '"severity": INFO', 1)
    assert broken != text, "the mutation did not land"
    assert (sample_drift(broken, golden) or "").startswith("the sample fence is not readable JSON")


def test_the_page_list_is_the_telemetry_pages_on_disk() -> None:
    on_disk = {path.relative_to(DOCS).as_posix() for pattern in TELEMETRY_PAGE_GLOBS for path in DOCS.glob(pattern)}
    assert on_disk == set(TELEMETRY_PAGES)


def test_every_titled_fence_is_claimed_and_every_claim_exists() -> None:
    found, read = titled_fences(DOCS)
    assert read >= MIN_PAGES_READ, f"read {read} telemetry pages"
    unclaimed, orphaned = claim_gaps(found, claims(CLAIMS_MODULE))
    assert unclaimed == [], f"fences no test claims: {unclaimed}"
    assert orphaned == [], f"claims naming no fence: {orphaned}"
    claimed = claims(CLAIMS_MODULE)
    assert claimed, "the claim registry is empty or unreadable"
    assert missing_tests(claimed, TEST_DIR) == []


def test_the_claim_check_reports_both_directions(tmp_path: Path) -> None:
    page = tmp_path / "reference" / "telemetry.md"
    page.parent.mkdir()
    page.write_text(
        '```yaml title="collector.yaml"\na: 1\n```\n\n```json title="ignored.json"\n{}\n```\n\n```sql\nselect 1\n```\n',
        encoding="utf-8",
    )
    found, read = titled_fences(tmp_path)
    assert (found, read) == ({"reference/telemetry.md::collector.yaml"}, 1)
    assert claim_gaps(found, {}) == (["reference/telemetry.md::collector.yaml"], [])
    assert claim_gaps(found, {"reference/telemetry.md::collector.yaml": "test_a"}) == ([], [])
    assert claim_gaps(found, {"reference/telemetry.md::gone.sql": "test_b"}) == (
        ["reference/telemetry.md::collector.yaml"],
        ["reference/telemetry.md::gone.sql"],
    )


def test_a_claim_naming_no_test_is_reported(tmp_path: Path) -> None:
    (tmp_path / "tests").mkdir()
    (tmp_path / "tests" / "test_x.py").write_text('def test_real() -> None:\n    rows("t.sql")\n', encoding="utf-8")
    assert missing_tests({"p.md::t.sql": "tests/test_x.py::test_real"}, tmp_path) == []
    gone = {"p.md::t.sql": "tests/test_x.py::test_gone", "p.md::u.sql": "tests/test_nope.py::test_real"}
    assert missing_tests(gone, tmp_path) == ["tests/test_nope.py::test_real", "tests/test_x.py::test_gone"]


def test_a_claim_whose_test_never_names_the_fence_is_reported(tmp_path: Path) -> None:
    (tmp_path / "tests").mkdir()
    (tmp_path / "tests" / "test_x.py").write_text('def test_real() -> None:\n    rows("t.sql")\n', encoding="utf-8")
    assert missing_tests({"p.md::t.sql": "tests/test_x.py::test_real"}, tmp_path) == []
    assert missing_tests({"p.md::other.sql": "tests/test_x.py::test_real"}, tmp_path) == ["tests/test_x.py::test_real"]


def test_claims_are_read_from_a_literal_without_importing(tmp_path: Path) -> None:
    module = tmp_path / "test_telemetry_docs.py"
    assert claims(module) == {}
    module.write_text('FENCE_CLAIMS: dict[str, str] = {"p.md::t.sql": "test_x"}\nraise SystemExit(1)\n', encoding="utf-8")
    assert claims(module) == {"p.md::t.sql": "test_x"}


def test_a_fence_is_found_by_its_title_and_never_guessed(tmp_path: Path) -> None:
    page = tmp_path / "page.md"
    page.write_text('```toml title="a.toml"\nx = 1\n```\n\n```toml title="dup.toml"\n```\n\n```toml title="dup.toml"\n```\n', encoding="utf-8")
    assert fence_by_title(page, "a.toml") == "x = 1"
    with pytest.raises(AssertionError, match="no fence titled"):
        fence_by_title(page, "gone.toml")
    with pytest.raises(AssertionError, match="2 fences titled"):
        fence_by_title(page, "dup.toml")


def mapping_keys(text: str) -> list[str]:
    """Backticked execution-record keys of the right column of the `{#execution-record-keys}` table."""
    start = text.index("{#execution-record-keys}")
    end = text.find("\n## ", start)
    section = text[start : end if end != -1 else len(text)]
    keys: list[str] = []
    for line in section.splitlines():
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        if line.startswith("|") and len(cells) == 3:
            keys += [key for key in re.findall(r"`([^`]+)`", cells[1]) if key not in MAPPING_NON_KEYS]
    return keys


def resolves(schema: dict, key: str) -> bool:
    """Whether `key` (`a.b`, `a[].b`, `a["k"]`) names a property, an array item or a map entry of `schema`."""
    node: dict = schema
    for token in re.findall(r'\[\]|\["[^"]*"\]|[A-Za-z_]\w*', key):
        while "$ref" in node:
            node = schema["$defs"][node["$ref"].rsplit("/", 1)[1]]
        if token == "[]":
            if "items" not in node:
                return False
            node = node["items"]
        elif token in node.get("properties", {}):
            node = node["properties"][token]
        elif isinstance(node.get("additionalProperties"), (dict, bool)) and node["additionalProperties"]:
            node = node["additionalProperties"] if isinstance(node["additionalProperties"], dict) else {}
        else:
            return False
    return True


def unresolved_mapping_keys(text: str, schema: dict) -> list[str]:
    return [key for key in mapping_keys(text) if not resolves(schema, key)]


def test_the_execution_record_column_names_keys_of_the_execution_record() -> None:
    text = REFERENCE.read_text(encoding="utf-8")
    schema = json.loads(EXECUTION_RECORD_SCHEMA.read_text(encoding="utf-8"))
    assert len(mapping_keys(text)) >= MIN_MAPPING_KEYS, mapping_keys(text)
    assert unresolved_mapping_keys(text, schema) == []


def test_a_wrong_execution_record_key_is_reported() -> None:
    text = REFERENCE.read_text(encoding="utf-8")
    schema = json.loads(EXECUTION_RECORD_SCHEMA.read_text(encoding="utf-8"))
    assert unresolved_mapping_keys(text, schema) == [], "the unmutated page must be green first"
    planted = text.replace("`process.parent.pid`", "`process.ppid`", 1)
    assert planted != text, "the mutation did not land"
    assert unresolved_mapping_keys(planted, schema) == ["process.ppid"]
