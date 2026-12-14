"""`contract_lane.py`: the shrink-only ratchet over the vendored lint scripts."""

from __future__ import annotations

import json
import re
from pathlib import Path

import contract_lane as lane
import pytest
import tomllib

FINDING = {
    "path": "/abs/golden/reports.json",
    "tool": "ocx",
    "pointer": "/properties/x",
    "rule": "JDOC-NAME-01",
    "severity": "must",
    "message": "planted",
}
KEY = ["JDOC-NAME-01", "ocx", "reports.json", "/properties/x"]


class Runner:
    """Stands in for `lane.run`: records each argv, answers lint calls with canned findings."""

    def __init__(self, findings=(), code=None, self_test_code=0, unpinned=None):
        self.calls: list[list[str]] = []
        self.findings = list(findings)
        self.code = code
        self.self_test_code = self_test_code
        # What the schema lint finds when the exemptions file lacks the listed pins; None leaves it at `findings`.
        self.unpinned = None if unpinned is None else list(unpinned)
        self.unpinned_texts: list[str] = []
        self.unpinned_paths: list[Path] = []

    def __call__(self, argv):
        self.calls.append(list(argv))
        if lane.SELF_TEST in argv:
            return self.self_test_code, ""
        if "surface_lint.py" in argv[3]:
            return 0, json.dumps({"findings": []})
        findings = self.findings
        exemptions = Path(argv[argv.index("--exemptions") + 1])
        if exemptions.name.startswith(lane.UNPINNED_PREFIX):
            self.unpinned_paths.append(exemptions)
            self.unpinned_texts.append(exemptions.read_text(encoding="utf-8"))
            if self.unpinned is not None:
                findings = self.unpinned
        code = self.code if self.code is not None else (1 if findings else 0)
        return code, json.dumps({"findings": findings})


@pytest.fixture
def dirs(tmp_path: Path):
    golden, laned = tmp_path / "golden", tmp_path / "lane"
    golden.mkdir()
    laned.mkdir()
    (tmp_path / "contract.toml").write_text("schema_version = 1\n", encoding="utf-8")
    return tmp_path


def _args(root: Path) -> list[str]:
    return [
        "lint",
        "--golden",
        str(root / "golden"),
        "--lane",
        str(root / "lane"),
        "--contract",
        str(root / "contract.toml"),
    ]


def _known(root: Path, keys) -> None:
    (root / "lane" / "known-findings.json").write_text(json.dumps(keys), encoding="utf-8")


def _go(monkeypatch, runner, root) -> int:
    monkeypatch.setattr(lane, "run", runner)
    return lane.main(_args(root))


def test_a_finding_not_in_known_findings_exits_1(monkeypatch, dirs, capsys):
    assert _go(monkeypatch, Runner([FINDING]), dirs) == 1
    assert "JDOC-NAME-01" in capsys.readouterr().out


def test_a_known_finding_no_longer_produced_exits_1(monkeypatch, dirs, capsys):
    _known(dirs, [KEY])
    assert _go(monkeypatch, Runner(), dirs) == 1
    assert "reports.json" in capsys.readouterr().out


def test_equal_sets_exit_0(monkeypatch, dirs):
    _known(dirs, [KEY])
    assert _go(monkeypatch, Runner([FINDING]), dirs) == 0


def test_a_missing_known_file_is_an_empty_set(monkeypatch, dirs):
    assert _go(monkeypatch, Runner(), dirs) == 0


def test_a_malformed_known_file_exits_2(monkeypatch, dirs):
    (dirs / "lane" / "known-findings.json").write_text("{nope", encoding="utf-8")
    assert _go(monkeypatch, Runner(), dirs) == 2


def test_exit_2_from_a_script_is_not_remapped_to_1(monkeypatch, dirs):
    assert _go(monkeypatch, Runner([FINDING], code=2), dirs) == 2


def test_a_self_test_failure_exits_2(monkeypatch, dirs):
    assert _go(monkeypatch, Runner(self_test_code=1), dirs) == 2


def test_the_ratchet_key_ignores_the_message(monkeypatch, dirs):
    _known(dirs, [KEY])
    reworded = {**FINDING, "message": "3 of 98 nodes", "path": "/elsewhere/reports.json"}
    assert _go(monkeypatch, Runner([reworded]), dirs) == 0


def test_a_finding_with_a_tool_and_a_file_but_no_place_is_keyed_by_the_root_not_its_message():
    root = {"path": "/abs/index.json", "tool": "ocx", "rule": "JSCH-08", "message": "object is open"}
    assert lane.key(root) == ["JSCH-08", "ocx", "index.json", "/"]
    gate = {"path": "/abs/exemptions.toml", "rule": "FAM-GATE-05", "message": "stale: pin"}
    assert lane.key(gate) == ["FAM-GATE-05", "", "exemptions.toml", "stale: pin"]


@pytest.mark.parametrize("exemptions", ["[[pin\n", None])
def test_a_failure_of_the_wrapper_itself_exits_2_with_its_cause(monkeypatch, dirs, capsys, exemptions):
    """A malformed or missing exemptions file is read by the wrapper, not a lint: exit 2, never a traceback's 1."""
    if exemptions is None:
        (dirs / "lane" / lane.PINNED).write_text(json.dumps({"JDOC-NAME-01": [KEY]}), encoding="utf-8")
    else:
        _pinned_lane(dirs, {"JDOC-NAME-01": [KEY]})
        (dirs / "lane" / "exemptions.toml").write_text(exemptions, encoding="utf-8")
    assert _go(monkeypatch, Runner(unpinned=[FINDING]), dirs) == 2
    assert capsys.readouterr().err.startswith("contract_lane: ")


def test_each_script_self_test_runs_first(monkeypatch, dirs):
    runner = Runner()
    _go(monkeypatch, runner, dirs)
    flags = [lane.SELF_TEST in c for c in runner.calls]
    assert flags.count(True) == 2
    assert flags == sorted(flags, reverse=True)


def test_every_script_runs_with_python3_dash_B_dash_I(monkeypatch, dirs):
    runner = Runner()
    _go(monkeypatch, runner, dirs)
    assert runner.calls
    assert all(c[:3] == ["python3", "-B", "-I"] for c in runner.calls)


def test_emit_known_prints_sorted_keys_and_exits_0(monkeypatch, dirs, capsys):
    other = {**FINDING, "rule": "JSCH-14", "pointer": "/a"}
    monkeypatch.setattr(lane, "run", Runner([FINDING, other]))
    assert lane.main([*_args(dirs), "--emit-known"]) == 0
    out = json.loads(capsys.readouterr().out)
    assert out == sorted(out)
    assert KEY in out
    assert len(out) == 2


def test_a_planted_camelcase_key_reds_through_the_real_schema_lint(monkeypatch, dirs, capsys):
    """evidence ev-contract-lint: the real schema_lint.py, only the surface lint is faked."""
    (dirs / "lane" / "vocabulary.toml").write_text("schema_version = 1\n", encoding="utf-8")
    (dirs / "lane" / "exemptions.toml").write_text("schema_version = 1\n", encoding="utf-8")
    schema = {
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://ocx.sh/schemas/planted.json",
        "type": "object",
        "additionalProperties": False,
        "properties": {"lazyMode": {"type": "boolean", "description": "x"}},
    }
    (dirs / "planted.json").write_text(json.dumps(schema), encoding="utf-8")
    (dirs / "contract.toml").write_text(
        'schema_version = 1\n[[schema]]\npath = "planted.json"\ndocument = "planted"\n'
        'tool = "ocx"\ndirection = "output"\nclass = "output"\nrole = "report"\n',
        encoding="utf-8",
    )
    _real_schema_lint_only(monkeypatch)
    assert lane.main(_args(dirs)) == 1
    assert "JDOC-NAME-01" in capsys.readouterr().out


PINS = (
    'schema_version = 1\n'
    '[[exemption]]\nrule = "JDOC-NAME-01"\ntool = "ocx"\npointer = "/p/os.version"\nreason = "r"\ndecision = "adr.md#why"\n'
    '[[pin]]\nrule = "JDOC-NAME-01"\ntool = "ocx"\nscope = "all"\nreason = "r"\ndecision = "adr.md#why"\n'
    '[[pin]]\nrule = "JDOC-NAME-06"\ntool = "ocx"\nscope = "all"\nreason = "r"\ndecision = "adr.md#why"\n'
)
OTHER_KEY = ["JDOC-NAME-01", "ocx", "config.json", "/properties/lazy-mode"]
OTHER = {**FINDING, "path": "/abs/golden/config.json", "pointer": "/properties/lazy-mode"}
SYSTEMATIC = {**FINDING, "rule": "JDOC-NAME-06", "pointer": "/$defs/X"}


def _pinned_lane(root: Path, listed: dict) -> None:
    (root / "lane" / "exemptions.toml").write_text(PINS, encoding="utf-8")
    (root / "lane" / lane.PINNED).write_text(json.dumps(listed), encoding="utf-8")


def test_the_listed_findings_of_a_pinned_rule_equal_the_unpinned_run(monkeypatch, dirs):
    _pinned_lane(dirs, {"JDOC-NAME-01": sorted([KEY, OTHER_KEY])})
    assert _go(monkeypatch, Runner(unpinned=[FINDING, OTHER]), dirs) == 0


def test_a_new_finding_of_a_pinned_rule_fails_and_names_the_rule(monkeypatch, dirs, capsys):
    _pinned_lane(dirs, {"JDOC-NAME-01": [KEY]})
    assert _go(monkeypatch, Runner(unpinned=[FINDING, OTHER]), dirs) == 1
    out = capsys.readouterr().out
    assert "JDOC-NAME-01" in out and "/properties/lazy-mode" in out


def test_a_listed_finding_of_a_pinned_rule_that_is_gone_fails_as_stale(monkeypatch, dirs, capsys):
    _pinned_lane(dirs, {"JDOC-NAME-01": sorted([KEY, OTHER_KEY])})
    assert _go(monkeypatch, Runner(unpinned=[FINDING]), dirs) == 1
    out = capsys.readouterr().out
    assert "no longer produced" in out and "/properties/lazy-mode" in out


def test_a_rule_that_is_not_in_the_pinned_file_is_not_compared(monkeypatch, dirs):
    _pinned_lane(dirs, {"JDOC-NAME-01": [KEY]})
    assert _go(monkeypatch, Runner(unpinned=[FINDING, SYSTEMATIC]), dirs) == 0


def test_the_second_run_drops_only_the_listed_pins_and_keeps_every_other_row(monkeypatch, dirs):
    _pinned_lane(dirs, {"JDOC-NAME-01": [KEY]})
    runner = Runner(unpinned=[FINDING])
    assert _go(monkeypatch, runner, dirs) == 0
    (text,) = runner.unpinned_texts
    raw = tomllib.loads(text)
    assert [(r["rule"], r["scope"]) for r in raw["pin"]] == [("JDOC-NAME-06", "all")]
    assert [r["rule"] for r in raw["exemption"]] == ["JDOC-NAME-01"]
    assert all(Path(r["decision"].partition("#")[0]).is_absolute() for r in raw["pin"] + raw["exemption"])
    (path,) = runner.unpinned_paths
    assert not path.exists(), "the temporary file is removed"


def test_a_gate_finding_of_the_second_run_is_not_compared(monkeypatch, dirs):
    gate = {"path": "/abs/exemptions.toml", "rule": "FAM-GATE-05", "severity": "must", "message": "stale: pin"}
    _pinned_lane(dirs, {"JDOC-NAME-01": [KEY]})
    assert _go(monkeypatch, Runner(unpinned=[FINDING, gate]), dirs) == 0


def test_the_script_self_tests_run_once_with_a_pinned_file(monkeypatch, dirs):
    _pinned_lane(dirs, {"JDOC-NAME-01": [KEY]})
    runner = Runner(unpinned=[FINDING])
    _go(monkeypatch, runner, dirs)
    assert sum(lane.SELF_TEST in c for c in runner.calls) == 2


def test_a_malformed_pinned_file_exits_2(monkeypatch, dirs):
    _pinned_lane(dirs, {})
    (dirs / "lane" / lane.PINNED).write_text(json.dumps([KEY]), encoding="utf-8")
    assert _go(monkeypatch, Runner(), dirs) == 2


def test_emit_pinned_prints_the_named_rules_with_sorted_keys(monkeypatch, dirs, capsys):
    (dirs / "lane" / "exemptions.toml").write_text(PINS, encoding="utf-8")
    monkeypatch.setattr(lane, "run", Runner(unpinned=[OTHER, FINDING, SYSTEMATIC]))
    assert lane.main([*_args(dirs), "--emit-pinned", "JDOC-NAME-01", "JDOC-NAME-10"]) == 0
    assert json.loads(capsys.readouterr().out) == {"JDOC-NAME-01": sorted([KEY, OTHER_KEY]), "JDOC-NAME-10": []}


def test_emit_pinned_without_names_reads_them_from_the_file(monkeypatch, dirs, capsys):
    _pinned_lane(dirs, {"JDOC-NAME-01": []})
    monkeypatch.setattr(lane, "run", Runner(unpinned=[FINDING]))
    assert lane.main([*_args(dirs), "--emit-pinned"]) == 0
    assert json.loads(capsys.readouterr().out) == {"JDOC-NAME-01": [KEY]}


def _planted_lane(root: Path, exemptions: str) -> None:
    """One clean schema document for tool ocx, a lane dir with the given exemptions, a decision file."""
    (root / "lane" / "vocabulary.toml").write_text("schema_version = 1\n", encoding="utf-8")
    (root / "lane" / "adr.md").write_text("# T\n\n## Why\n", encoding="utf-8")
    (root / "lane" / "exemptions.toml").write_text("schema_version = 1\n" + exemptions, encoding="utf-8")
    schema = {
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://ocx.sh/schemas/planted.json",
        "type": "object",
        "additionalProperties": False,
        "properties": {"state": {"type": "string", "description": "x"}},
    }
    (root / "planted.json").write_text(json.dumps(schema), encoding="utf-8")
    (root / "contract.toml").write_text(
        'schema_version = 1\n[[schema]]\npath = "planted.json"\ndocument = "planted"\n'
        'tool = "ocx"\ndirection = "output"\nclass = "output"\nrole = "report"\n',
        encoding="utf-8",
    )


def _real_schema_lint_only(monkeypatch, self_tests=False):
    """The real schema lint, a faked surface lint; the vendored self-tests (about 20 s each) run only when asked."""
    real = lane.run

    def run(argv):
        if lane.SELF_TEST in argv:
            return real(argv) if self_tests else (0, "")
        if "surface_lint.py" in argv[3]:
            return 0, json.dumps({"findings": []})
        return real(argv)

    monkeypatch.setattr(lane, "run", run)


STALE_ROW = (
    '\n[[exemption]]\nrule = "JDOC-NAME-01"\ntool = "ocx"\npointer = "/properties/gone"\n'
    'reason = "r"\ndecision = "adr.md#why"\n'
)


def test_a_row_that_matches_nothing_exits_1_with_the_gate_finding_not_2(monkeypatch, dirs, capsys):
    """FAM-GATE-05 carries no tool field: the wrapper must key it, not crash on it."""
    _planted_lane(dirs, STALE_ROW)
    _real_schema_lint_only(monkeypatch)
    assert lane.main(_args(dirs)) == 1
    out = capsys.readouterr()
    assert "FAM-GATE-05" in out.out, out.err + out.out


def test_two_stale_rows_are_two_findings(monkeypatch, dirs, capsys):
    _planted_lane(dirs, STALE_ROW + STALE_ROW.replace("/properties/gone", "/properties/also_gone"))
    _real_schema_lint_only(monkeypatch)
    assert lane.main([*_args(dirs), "--emit-known"]) == 0
    stale = [k for k in json.loads(capsys.readouterr().out) if k[0] == "FAM-GATE-05"]
    assert len(stale) == 2 and len({tuple(k) for k in stale}) == 2


# --- the committed lane files ---------------------------------------------------------------

REPO = Path(__file__).resolve().parents[2]
LANE = REPO / "crates/ocx_schema/contract/lane"
ADR = REPO / ".claude/artifacts/adr_interface_freeze.md"
LANE_FILES = ("vocabulary.toml", "exemptions.toml")

# A rule whose fix is help text is fixed in the command definitions (the owner's help-text ruling), so a finding of
# it never belongs in the shrink-only file, which exists for what no pipeline fixes.
HELP_TEXT_RULES = {
    "ARGS-CMD-02": "a flag value name is help text, fixed by one name per role",
    "ARGS-CMD-03": "an operand value name is help text, fixed by one name per role",
    "ARGS-CMD-09": "a command summary opens with its own verb, which is help text",
    "ARGS-VAL-19": "the first line of a flag help is help text",
    "FAM-VOC-12": "the value names of one flag are help text",
    "SEAM-01": "the variable a flag names is linked in its help, fixed by the generated tag",
    "SEAM-16": "the env and config tags of a flag help are generated help text",
}
# A rule whose fix rewrites a gated golden is fixed once, before the tag baselines the goldens
# (the owner's ruling on moving the goldens and the bounds pass); afterwards the fix would be a break.
GOLDEN_MOVING_RULES = {
    "JDOC-NAME-18": "the integer bound is one generator pass over every schema golden",
    "JSCH-11": "the uint format is replaced by a minimum and a maximum in the same pass",
    "JDOC-NAME-13": "the date-time format on a timestamp key rewrites its golden",
    "JDOC-EVO-02": "the errors schema_version constant rewrites the errors golden",
    "JSCH-14": "a description on a node rewrites its golden",
    "FAM-VOC-20": "the uri format on a url key rewrites the reports golden",
}


def slug(heading: str) -> str:
    """The anchor a Markdown renderer gives a heading: lower case, punctuation dropped, spaces to hyphens."""
    text = re.sub(r"[^\w\- ]", "", heading.strip().lower())
    return text.replace(" ", "-")


def anchors(text: str) -> set[str]:
    """Every heading anchor of a Markdown file, ignoring fenced code."""
    found, fenced = set(), False
    for line in text.splitlines():
        if line.startswith("```"):
            fenced = not fenced
        elif not fenced and (m := re.match(r"#{1,6}\s+(.*)", line)):
            found.add(slug(m.group(1)))
    return found


def decisions(path: Path) -> list[tuple[str, str]]:
    """(rule, decision) of every exemption and pin row of an exemptions file."""
    raw = tomllib.loads(path.read_text(encoding="utf-8"))
    return [(r["rule"], r["decision"]) for table in ("exemption", "pin") for r in raw.get(table, [])]


def missing_anchors(path: Path) -> list[str]:
    bad = []
    for rule, decision in decisions(path):
        name, _, anchor = decision.partition("#")
        target = path.parent / name
        if not target.is_file():
            bad.append(f"{rule}: {decision} is not a file")
        elif anchor not in anchors(target.read_text(encoding="utf-8")):
            bad.append(f"{rule}: {decision} is not a heading of {target.name}")
    return bad


def cited_pins(*files: Path) -> set[int]:
    """The numbers of every proposed pin (number 11 and up) that a lane file cites, by anchor or by name."""
    text = "\n".join(f.read_text(encoding="utf-8") for f in files)
    cited = {int(n) for n in re.findall(r"#pin-k(\d+)", text)} | {int(n) for n in re.findall(r"pin K(\d+)", text)}
    return {n for n in cited if n >= 11}


def pin_status(adr: str, number: int) -> str | None:
    """`proposed` or `ruled by the owner` from the section of one pin of the decision record."""
    section = re.search(rf"^### Pin K{number}\n(.*?)(?=^### |^## |\Z)", adr, re.MULTILINE | re.DOTALL)
    marker = re.search(r"\b(proposed|ruled by the owner)\b", section.group(1)) if section else None
    return marker.group(1) if marker else None


def forbidden_in_known(known: list[list[str]]) -> list[str]:
    """Why each key may not sit in known-findings.json; empty when the file is clean."""
    why = {**HELP_TEXT_RULES, **GOLDEN_MOVING_RULES}
    return [f"{' '.join(k)}: {why[k[0]]}" for k in known if k[0] in why]


# A tool the lane vocabulary does not list is foreign: its hits print as info and no exemption row
# can be stale for it. The run proves the committed files load; it cannot prove their rows match.
FIXTURE_SURFACE = {
    "schema_version": 1,
    "tool": "fixture",
    "extractor": {"kind": "clap", "framework": "clap", "recovered_fields": [], "lost_fields": []},
    "root": {"path": [], "args": [], "commands": []},
}
FIXTURE_SCHEMA = {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "$id": "https://ocx.sh/schemas/fixture.json",
    "type": "object",
    "additionalProperties": False,
    "properties": {"state": {"type": "string", "description": "x"}},
}


def test_the_committed_lane_files_load_under_the_real_scripts_and_self_tests(tmp_path, capsys):
    """evidence ev-lane-load: the real scripts and self-tests, the committed lane files, fixture documents, no cargo.

    Against a fixture of a foreign tool every pinned row is "no longer produced", so the one code is 1; a
    load failure of a lane file is 2, and a wrapper that returned 1 without running would print no row.
    """
    golden = tmp_path / "golden"
    golden.mkdir()
    (golden / "surface.json").write_text(json.dumps(FIXTURE_SURFACE), encoding="utf-8")
    (golden / "fixture.json").write_text(json.dumps(FIXTURE_SCHEMA), encoding="utf-8")
    contract = tmp_path / "contract.toml"
    contract.write_text(
        'schema_version = 1\n[[schema]]\npath = "golden/fixture.json"\ndocument = "fixture"\n'
        'tool = "fixture"\ndirection = "output"\nclass = "output"\nrole = "report"\n',
        encoding="utf-8",
    )
    code = lane.main(["lint", "--golden", str(golden), "--lane", str(LANE), "--contract", str(contract)])
    out = capsys.readouterr()
    assert code == 1, out.err + out.out
    assert "no longer produced" in out.out, out.err + out.out


def test_every_committed_schema_row_matches_a_finding_of_the_real_goldens(monkeypatch):
    """evidence ev-lane-match: the real tool name and the real schema goldens; only the surface lint is faked.

    A row for a document place that no longer exists is a FAM-GATE-05 key. The surface-side rows are
    proved by `task contract:lint` over the surface golden, which this test does not read.
    """
    _real_schema_lint_only(monkeypatch)
    golden, contract = REPO / "crates/ocx_schema/tests/golden", REPO / "crates/ocx_schema/contract/contract.toml"
    found = lane.collect(golden, LANE, contract)
    assert [k for k in found if k[0] == "FAM-GATE-05"] == []
    # With every row answering, the plain run is empty; the run without the pins is the reader floor.
    unpinned = lane.collect_pinned(golden, LANE, contract, set(lane.load_pinned(LANE / lane.PINNED)))
    assert any(unpinned.values()), "the pins are lifted and the real goldens give no finding: the reader read nothing"


# A scope-all pin of a schema rule hides every new violation of that rule, so its kept places are listed in
# `pinned-findings.json`; a rule here is a systematic deviation with no finite list.
NO_LIST_PINS = {"JDOC-NAME-06"}


def test_every_scope_all_pin_is_listed_in_the_pinned_file_or_named_without_a_list():
    raw = tomllib.loads((LANE / "exemptions.toml").read_text(encoding="utf-8"))
    all_scope = {p["rule"] for p in raw["pin"] if p["scope"] == "all"}
    listed = lane.load_pinned(LANE / lane.PINNED)
    assert all_scope - set(listed) == NO_LIST_PINS
    assert not NO_LIST_PINS & set(listed)
    assert all(listed[rule] for rule in listed), "a pinned rule with an empty list sees no kept place"
    assert set(listed) <= all_scope, "a listed rule has no scope-all pin"


def test_every_exemption_decision_file_exists_and_cites_an_anchor_in_the_adr():
    rows = decisions(LANE / "exemptions.toml")
    assert len(rows) >= 25, "the reader found almost no rows"
    assert missing_anchors(LANE / "exemptions.toml") == []
    assert any(d.endswith("#pin-k13") for _, d in rows), "a proposed pin is accepted"


def test_an_anchor_that_is_not_a_heading_is_refused(tmp_path):
    (tmp_path / "adr.md").write_text("# T\n\n### Pin K11\n\n```\n### Pin K12\n```\n", encoding="utf-8")
    rows = (
        'schema_version = 1\n[[exemption]]\nrule = "X-1"\ntool = "t"\npointer = "p"\nreason = "r"\ndecision = "{}"\n'
    )
    for decision, expected in (("adr.md#pin-k11", []), ("adr.md#pin-k12", ["X-1: adr.md#pin-k12 is not a heading of adr.md"]),
                               ("gone.md#pin-k11", ["X-1: gone.md#pin-k11 is not a file"])):
        (tmp_path / "exemptions.toml").write_text(rows.format(decision), encoding="utf-8")
        assert missing_anchors(tmp_path / "exemptions.toml") == expected


def test_every_new_pin_is_marked_proposed_until_the_owner_rules(capsys):
    adr = ADR.read_text(encoding="utf-8")
    cited = cited_pins(*(LANE / name for name in LANE_FILES))
    assert {11, 12, 13, 14, 15} <= cited, "a lane file stopped citing a pin of the triage"
    status = {n: pin_status(adr, n) for n in sorted(cited)}
    assert all(status.values()), {n: s for n, s in status.items() if not s}
    with capsys.disabled():
        print("\npins proposed, awaiting the owner:", ", ".join(f"K{n}" for n, s in status.items() if s == "proposed") or "none")


def test_a_pin_without_the_marker_is_refused():
    marked = "### Pin K11\n\n- Status: proposed until the owner rules.\n\n### Pin K12\n\n- Kept: x.\n\n## Links\n"
    assert pin_status(marked, 11) == "proposed"
    assert pin_status(marked, 12) is None
    assert pin_status(marked, 13) is None
    assert pin_status("### Pin K11\n\nruled by the owner on 2027-01-02.\n", 11) == "ruled by the owner"


@pytest.mark.parametrize("rule", sorted({**HELP_TEXT_RULES, **GOLDEN_MOVING_RULES}))
def test_a_planted_key_of_a_barred_rule_is_refused(rule, tmp_path):
    known = tmp_path / lane.KNOWN
    known.write_text(json.dumps([[rule, "ocx", "surface.json", "x"]]), encoding="utf-8")
    assert forbidden_in_known(lane.load_known(known)) != []
    known.write_text(json.dumps([["ARGS-CMD-12", "ocx", "surface.json", "x"]]), encoding="utf-8")
    assert forbidden_in_known(lane.load_known(known)) == []


def test_the_known_findings_file_holds_no_help_text_finding_and_none_whose_fix_moves_a_golden(tmp_path):
    assert not set(HELP_TEXT_RULES) & set(GOLDEN_MOVING_RULES)
    assert all(HELP_TEXT_RULES.values()) and all(GOLDEN_MOVING_RULES.values())
    assert forbidden_in_known(lane.load_known(LANE / lane.KNOWN)) == []
    empty = tmp_path / lane.KNOWN
    assert forbidden_in_known(lane.load_known(empty)) == []
    empty.write_text("[]", encoding="utf-8")
    assert forbidden_in_known(lane.load_known(empty)) == []
