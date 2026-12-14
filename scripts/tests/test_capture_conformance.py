# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""`scripts/capture_conformance.py`: argv guard, redaction, table and pointer guard.

No test runs `ocx`: the runner takes the binary as a parameter and is driven
with a fake script that prints a fixed document.
"""

from __future__ import annotations

import copy
import json
import os
import shutil
import stat
import sys
from pathlib import Path

import capture_conformance as cap
import pytest


def test_an_argv_without_offline_is_refused() -> None:
    with pytest.raises(cap.UsageError, match="--offline"):
        cap.build_argv(["version"])
    assert cap.build_argv(["--offline", "version"]) == [
        "--offline",
        "--format",
        "json",
        "version",
    ]


def test_a_planted_tmp_home_is_rewritten_to_the_conformance_home(
    tmp_path: Path,
) -> None:
    def doc(home: Path, project: Path) -> dict:
        return {
            "ocx_home": f"{home}/.ocx",
            "project": f"{project}/ocx.toml",
            "list": [f"{home}/.config/ocx"],
        }

    outs = []
    for name in ("a", "b"):
        home, project = tmp_path / name / "home", tmp_path / name / "proj"
        outs.append(cap.redact(doc(home, project), str(home), str(project), ()))
    assert outs[0] == outs[1]
    assert outs[0]["ocx_home"] == f"{cap.CONFORMANCE_HOME}/.ocx"
    assert outs[0]["project"] == f"{cap.CONFORMANCE_PROJECT}/ocx.toml"
    assert outs[0]["list"] == [f"{cap.CONFORMANCE_HOME}/.config/ocx"]


def test_clock_values_and_project_key_are_redacted_by_pointer() -> None:
    document = {
        "project_key": "0123456789abcdef",
        "stamp_written_at": "2031-01-01T00:00:00Z",
        "lock": {"generated_at": "2031-01-01T00:00:00Z"},
        "watch_set": [
            {
                "path": "/h/state/projects/0123456789abcdef/consent.json",
                "modified_at": "2031-02-02T00:00:00Z",
            },
            {"path": "/h/other", "present": False},
        ],
    }
    out = cap.redact(copy.deepcopy(document), "/h", "/p", cap.CLOCKS)
    assert out["project_key"] == cap.FIXED_PROJECT_KEY
    assert out["stamp_written_at"] == cap.FIXED_CLOCK
    assert out["lock"]["generated_at"] == cap.FIXED_CLOCK
    assert out["watch_set"][0]["modified_at"] == cap.FIXED_CLOCK
    assert cap.FIXED_PROJECT_KEY in out["watch_set"][0]["path"]
    assert "0123456789abcdef" not in json.dumps(out)
    assert "modified_at" not in out["watch_set"][1]
    assert document["lock"]["generated_at"] == "2031-01-01T00:00:00Z"


def test_the_table_names_every_committed_captured_case() -> None:
    committed = {p.name for p in cap.CORPUS.glob("captured_*") if p.is_dir()}
    assert len(committed) >= 25
    assert set(cap.TABLE) == committed
    for case in cap.TABLE.values():
        assert "--offline" in case.argv


def _fake_ocx(tmp_path: Path) -> Path:
    """A script that prints the run's own home and working directory, like a report that holds paths.

    An argv holding `bad` prints no JSON; one holding `drift` exits 88.
    """
    script = tmp_path / "fake-ocx"
    script.write_text(
        f"#!{sys.executable}\n"
        "import json, os, sys\n"
        "if 'bad' in sys.argv:\n"
        "    print('not json')\n"
        "    sys.exit(1)\n"
        "print(json.dumps({'schema_version': 2, 'ocx_home': os.environ['OCX_HOME'],"
        " 'project': os.getcwd() + '/ocx.toml'}))\n"
        "sys.exit(88 if 'drift' in sys.argv else 0)\n"
    )
    script.chmod(script.stat().st_mode | stat.S_IEXEC)
    return script


def test_the_runner_writes_instance_json_only_and_is_deterministic(
    tmp_path: Path,
) -> None:
    fake = _fake_ocx(tmp_path)
    case = cap.Case(["--offline", "about"], "project")
    out1, out2 = tmp_path / "o1", tmp_path / "o2"
    for out in (out1, out2):
        cap.capture({"captured_demo": case}, fake, out)
    first = (out1 / "captured_demo" / "instance.json").read_bytes()
    assert first == (out2 / "captured_demo" / "instance.json").read_bytes()
    parsed = json.loads(first)
    assert parsed["ocx_home"] == f"{cap.CONFORMANCE_HOME}/.ocx"
    assert parsed["project"] == f"{cap.CONFORMANCE_PROJECT}/ocx.toml"
    assert sorted(p.name for p in (out1 / "captured_demo").iterdir()) == [
        "instance.json"
    ]


def test_every_expect_pointer_names_a_property_of_its_root_schema(
    tmp_path: Path,
) -> None:
    read, bad = cap.check_pointers(cap.CORPUS, cap.GOLDEN)
    assert read >= 7
    assert bad == []

    planted = tmp_path / "corpus"
    shutil.copytree(cap.CORPUS, planted)
    expect = planted / "synthetic_omitted_optional" / "expect.json"
    data = json.loads(expect.read_text())
    data["absent"][0] = "/renamed_key"
    expect.write_text(json.dumps(data))
    _, bad = cap.check_pointers(planted, cap.GOLDEN)
    assert bad == [("synthetic_omitted_optional", "/renamed_key")]


def _json(path: Path) -> dict:
    return json.loads(path.read_text())


@pytest.mark.parametrize("case", ["captured_version", "captured_version_verbose"])
def test_the_version_cases_carry_the_current_contract_versions(case: str) -> None:
    contract = _json(cap.CORPUS / case / "instance.json")["contract"]
    reports = _json(cap.GOLDEN / "reports.json")
    errors = _json(cap.GOLDEN / "errors.json")
    assert contract["errors"] == errors["properties"]["schema_version"]["const"]
    assert len(contract["reports"]) >= 60
    for root, version in contract["reports"].items():
        ref = reports["reports"][root]["$ref"].rsplit("/", 1)[-1]
        assert (
            version == reports["$defs"][ref]["properties"]["schema_version"]["const"]
        ), root


def test_the_report_then_fail_case_exits_with_the_pending_work_code() -> None:
    expect = _json(cap.CORPUS / "synthetic_report_then_fail" / "expect.json")
    assert expect["exit_code"] == 88
    assert expect["outcome"] == "failed_with_report"


def test_a_filter_with_no_match_case_exists() -> None:
    case = cap.CORPUS / "synthetic_index_list_no_match"
    expect, instance = _json(case / "expect.json"), _json(case / "instance.json")
    assert (expect["root"], expect["exit_code"], expect["outcome"]) == (
        "Tags",
        0,
        "success",
    )
    assert len(instance["items"]) == 1
    assert instance["items"][0]["tags"] == []


def test_the_drift_and_blocked_rows_produce_the_committed_cases() -> None:
    drift = cap.CORPUS / "captured_update_check_drift"
    assert _json(drift / "expect.json")["exit_code"] == 88
    assert _json(drift / "instance.json")["metadata_changed"] is True
    row = cap.TABLE["captured_update_check_drift"]
    assert (row.cwd, row.argv) == ("project_stale", ["--offline", "update", "--check"])

    blocked = cap.CORPUS / "captured_error_offline_index_blocked"
    assert (
        _json(blocked / "instance.json")["error"]["detail"]
        == "index_resolution_blocked"
    )
    assert _json(blocked / "expect.json")["root"] == "ErrorDocument"
    assert cap.TABLE["captured_error_offline_index_blocked"].argv == [
        "--offline",
        "package",
        "env",
        "ocx.sh/nope/x:1",
    ]


def _seed(out: Path, names: list[str], exit_code: int = 0) -> None:
    for name in names:
        (out / name).mkdir(parents=True)
        (out / name / "instance.json").write_text("old\n")
        (out / name / "expect.json").write_text(json.dumps({"exit_code": exit_code}))


def test_a_failing_case_leaves_every_committed_instance_unchanged(
    tmp_path: Path,
) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    names = ["captured_a", "captured_b", "captured_c"]
    _seed(out, names)
    table = {
        "captured_a": cap.Case(["--offline", "about"]),
        "captured_b": cap.Case(["--offline", "bad"]),
        "captured_c": cap.Case(["--offline", "about"]),
    }
    with pytest.raises(cap.CaptureError):
        cap.capture(table, fake, out)
    for name in names:
        assert (out / name / "instance.json").read_text() == "old\n"


def test_a_captured_exit_code_that_differs_from_the_expectation_fails_the_run(
    tmp_path: Path,
) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    _seed(out, ["captured_a"], exit_code=79)
    table = {"captured_a": cap.Case(["--offline", "drift"])}
    with pytest.raises(cap.CaptureError, match=r"88.*79"):
        cap.capture(table, fake, out)
    assert (out / "captured_a" / "instance.json").read_text() == "old\n"


def test_a_matching_exit_code_is_written(tmp_path: Path) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    _seed(out, ["captured_a"], exit_code=88)
    cap.capture({"captured_a": cap.Case(["--offline", "drift"])}, fake, out)
    assert (out / "captured_a" / "instance.json").read_text() != "old\n"


_CANNOT_BLOCK_WRITES = pytest.mark.skipif(
    sys.platform == "win32" or (hasattr(os, "geteuid") and os.geteuid() == 0),
    reason="chmod does not block a write on Windows, and a root user can write into a read-only directory",
)


@_CANNOT_BLOCK_WRITES
def test_an_unwritable_target_directory_leaves_the_corpus_and_no_temporary_file(
    tmp_path: Path,
) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    names = ["captured_a", "captured_b", "captured_c"]
    _seed(out, names)
    table = {n: cap.Case(["--offline", "about"]) for n in names}
    (out / "captured_b").chmod(0o555)
    try:
        with pytest.raises(cap.CaptureError, match="captured_b"):
            cap.capture(table, fake, out)
    finally:
        (out / "captured_b").chmod(0o755)
    for name in names:
        assert (out / name / "instance.json").read_text() == "old\n"
        assert sorted(p.name for p in (out / name).iterdir()) == [
            "expect.json",
            "instance.json",
        ]


@_CANNOT_BLOCK_WRITES
def test_a_failed_publish_removes_the_directory_it_created_for_a_new_case(
    tmp_path: Path,
) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    _seed(out, ["captured_b"])
    table = {
        n: cap.Case(["--offline", "about"]) for n in ("captured_new", "captured_b")
    }
    (out / "captured_b").chmod(0o555)
    try:
        with pytest.raises(cap.CaptureError, match="captured_b"):
            cap.capture(table, fake, out)
    finally:
        (out / "captured_b").chmod(0o755)
    assert not (out / "captured_new").exists()


def test_a_failed_rename_removes_every_temporary_file_not_yet_moved(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    names = ["captured_a", "captured_b", "captured_c"]
    _seed(out, names)
    real, calls = os.replace, []

    def flaky(src: object, dst: object) -> None:
        calls.append(src)
        if len(calls) == 2:
            raise OSError("disk full")
        real(src, dst)

    monkeypatch.setattr(cap.os, "replace", flaky)
    table = {n: cap.Case(["--offline", "about"]) for n in names}
    with pytest.raises(cap.CaptureError, match="disk full"):
        cap.capture(table, fake, out)
    assert list(out.rglob(".instance.json.tmp")) == []
    assert (out / "captured_a" / "instance.json").read_text() != "old\n"
    assert (out / "captured_b" / "instance.json").read_text() == "old\n"


def test_a_missing_out_expect_json_falls_back_to_the_committed_corpus(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    fake = _fake_ocx(tmp_path)
    committed = tmp_path / "committed"
    _seed(committed, ["captured_a"], exit_code=79)
    monkeypatch.setattr(cap, "CORPUS", committed)
    out = tmp_path / "fresh"
    with pytest.raises(cap.CaptureError, match=r"88.*79"):
        cap.capture({"captured_a": cap.Case(["--offline", "drift"])}, fake, out)
    assert not out.exists()


def test_a_case_with_no_expect_json_anywhere_is_reported(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    fake = _fake_ocx(tmp_path)
    monkeypatch.setattr(cap, "CORPUS", tmp_path / "empty")
    cap.capture(
        {"captured_a": cap.Case(["--offline", "about"])}, fake, tmp_path / "fresh"
    )
    assert (
        "no expect.json for captured_a: exit status not checked"
        in capsys.readouterr().out
    )


def test_the_cases_a_run_cannot_reproduce_are_marked_with_a_reason() -> None:
    marked = {n for n, c in cap.TABLE.items() if c.keep_by_hand}
    assert marked == {
        "captured_error_context_identifier",
        "captured_shell_state",
        "captured_shell_state_verbose",
    }


def test_a_default_run_skips_a_marked_case_and_a_named_run_captures_it(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    fake = _fake_ocx(tmp_path)
    out = tmp_path / "corpus"
    _seed(out, ["captured_a", "captured_b"])
    monkeypatch.setattr(
        cap,
        "TABLE",
        {
            "captured_a": cap.Case(["--offline", "about"]),
            "captured_b": cap.Case(
                ["--offline", "about"], keep_by_hand="needs a hand edit"
            ),
        },
    )
    assert cap.main(["--ocx", str(fake), "--out", str(out)]) == 0
    assert (out / "captured_a" / "instance.json").read_text() != "old\n"
    assert (out / "captured_b" / "instance.json").read_text() == "old\n"
    printed = capsys.readouterr().out
    assert "captured_b" in printed and "needs a hand edit" in printed
    assert cap.main(["--ocx", str(fake), "--out", str(out), "captured_b"]) == 0
    assert (out / "captured_b" / "instance.json").read_text() != "old\n"


def test_main_exits_2_on_an_unknown_case_a_missing_binary_and_a_usage_error(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    fake = _fake_ocx(tmp_path)
    assert cap.main(["--ocx", str(fake), "--out", str(tmp_path), "nope"]) == 2
    assert cap.main(["--ocx", str(tmp_path / "missing"), "--out", str(tmp_path)]) == 2
    monkeypatch.setattr(cap, "TABLE", {"captured_a": cap.Case(["about"])})
    assert cap.main(["--ocx", str(fake), "--out", str(tmp_path)]) == 2


def test_main_exits_1_when_a_case_prints_no_json(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    fake = _fake_ocx(tmp_path)
    monkeypatch.setattr(cap, "TABLE", {"captured_a": cap.Case(["--offline", "bad"])})
    assert cap.main(["--ocx", str(fake), "--out", str(tmp_path / "o")]) == 1
