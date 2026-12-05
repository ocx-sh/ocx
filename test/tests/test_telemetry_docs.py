# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""The examples of the telemetry pages run as written, against the capture OTLP collector.

Each test takes a fence of a page by its title through `src.doc_fences`, applies the one change the
test states, and reads what arrived on the wire. A fence this module runs is claimed in `FENCE_CLAIMS`.
"""

from __future__ import annotations

import copy
import json
import re
import shlex
import statistics
import subprocess
import time
import tomllib
from pathlib import Path

import duckdb
import pytest
import yaml

from src import otelcol
from src.doc_fences import fence_by_title, fences
from src.helpers import make_package
from src.otlp_fixture import OtlpCollector
from src.registry import fetch_platform_manifest_digest
from src.runner import OcxRunner, PackageInfo
from src.telemetry_helpers import (
    package_with_dependency,
    unsigned_package_under_signing_policy,
)

pytestmark = pytest.mark.command("install")

REPO_ROOT = Path(__file__).resolve().parents[2]

# Every titled yaml, toml, sql or csv fence on a telemetry page is claimed here, as
# "<page under docs/>::<fence title>": "<module under test/>::<test function>".
# test/lint/test_telemetry_docs.py checks both directions and that each named test exists.
FENCE_CLAIMS: dict[str, str] = {
    "guides/telemetry.mdx::config.toml": "tests/test_telemetry_docs.py::test_guide_config_block_arms",
    "guides/telemetry-collector.mdx::collector.yaml": "tests/test_telemetry_docs.py::test_collector_local_recipe",
    "guides/telemetry-ci-join.mdx::workflow-env.yaml": "tests/test_telemetry_docs.py::test_join_queries",
    "guides/telemetry-ci-join.mdx::join-views.sql": "tests/test_telemetry_docs.py::test_join_queries",
    "guides/telemetry-ci-join.mdx::runs-by-attempt.sql": "tests/test_telemetry_docs.py::test_join_queries",
    "guides/telemetry-ci-join.mdx::invocation-join.sql": "tests/test_telemetry_docs.py::test_join_queries",
    "guides/telemetry-analyze.mdx::views.sql": "tests/test_telemetry_docs.py::test_analyze_queries",
    "guides/telemetry-analyze.mdx::top-commands.sql": "tests/test_telemetry_docs.py::test_analyze_queries",
    "guides/telemetry-analyze.mdx::failure-rate.sql": "tests/test_telemetry_docs.py::test_analyze_queries",
    "guides/telemetry-analyze.mdx::duration-percentiles.sql": "tests/test_telemetry_docs.py::test_analyze_queries",
    "guides/telemetry-analyze.mdx::top-packages.sql": "tests/test_telemetry_docs.py::test_package_queries",
    "guides/telemetry-analyze.mdx::failing-packages.sql": "tests/test_telemetry_docs.py::test_package_queries",
    "guides/telemetry-analyze.mdx::publish-packages.sql": "tests/test_telemetry_docs.py::test_package_queries",
    "guides/telemetry-analyze.mdx::public-namespaces.csv": "tests/test_telemetry_docs.py::test_package_queries",
}

ANALYZE = REPO_ROOT / "website/src/content/docs/guides/telemetry-analyze.mdx"
VIEWS_PATH = "otel-out/records.jsonl"
SEND_SCRIPT = REPO_ROOT / "test/doc_scripts/telemetry__collector-send.sh"
# The 500 ms default deadline would drop a send under load and skew the exact counts below.
DEADLINE = {"OTEL_EXPORTER_OTLP_TIMEOUT": "10000"}


def _wait_for_requests(collector: otelcol.Collector, count: int) -> None:
    """Block until the file exporter has written `count` request lines, or fail."""
    deadline = time.monotonic() + 30
    while True:
        text = (
            collector.output.read_text(encoding="utf-8")
            if collector.output.exists()
            else ""
        )
        if len([line for line in text.splitlines() if line.strip()]) >= count:
            return
        assert time.monotonic() < deadline, (
            f"fewer than {count} requests in {collector.output}"
        )
        time.sleep(0.1)


def _load_views(
    page: Path, title: str, collector: otelcol.Collector
) -> duckdb.DuckDBPyConnection:
    """A DuckDB connection with the page's views fence loaded over the collector's own output file.

    The canonicalization is one substitution: the fence reads `otel-out/records.jsonl`, and the test
    points that path at the output file of the run, asserted to occur exactly once.
    """
    views = fence_by_title(page, title)
    assert views.count(VIEWS_PATH) == 1, views
    db = duckdb.connect()
    db.execute(views.replace(VIEWS_PATH, collector.output.as_posix()))
    return db


def test_guide_config_block_arms(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """The guide's config.toml arms export and carries its resource attribute onto the wire.

    The canonicalization is one line: the placeholder endpoint is replaced by the capture server, and
    the test asserts that line occurs exactly once so the replacement cannot silently miss.
    """
    body = fence_by_title(
        REPO_ROOT / "website/src/content/docs/guides/telemetry.mdx", "config.toml"
    )
    placeholder = 'endpoint = "https://collector.example:4318"'
    assert body.count(placeholder) == 1, body
    (ocx.ocx_home / "config.toml").write_text(
        body.replace(placeholder, f'endpoint = "{otlp_collector.endpoint}"'),
        encoding="utf-8",
    )

    ocx.run("package", "install", published_package.short)

    assert len(otlp_collector.log_posts) == 1
    assert otlp_collector.exports[0]["resource"]["team"] == "platform", (
        otlp_collector.exports[0]["resource"]
    )


def test_collector_local_recipe(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
) -> None:
    """The collector guide's collector.yaml and send script receive a command record, and its grep output matches the page.

    The canonicalization is two substitutions: the fence's port and its output path become the free port
    and the temp path of the run. Each is asserted to occur exactly once so a replacement cannot miss.
    The send command is read from `telemetry__collector-send.sh`, so a wrong variable or port in the
    script fails here.
    """
    page = REPO_ROOT / "website/src/content/docs/guides/telemetry-collector.mdx"
    body = fence_by_title(page, "collector.yaml")
    port, path = "127.0.0.1:4318", "./otel-out/records.jsonl"
    assert body.count(port) == 1 and body.count(path) == 1, body

    text = page.read_text(encoding="utf-8")
    pin = tomllib.loads((REPO_ROOT / "ocx.toml").read_text(encoding="utf-8"))["group"][
        "test"
    ]["tools"]["otelcol"].rsplit(":", 1)[1]
    shown = set(re.findall(r"otelcol:(\d+\.\d+\.\d+)", text)) | set(
        re.findall(r"version (\d+\.\d+\.\d+)", text)
    )
    assert shown == {pin}, f"the page names otelcol {shown}, the toolchain pin is {pin}"

    script = SEND_SCRIPT.read_text(encoding="utf-8")
    words = shlex.split(
        script.split("# region cast\n", 1)[1].split("# endregion cast", 1)[0]
    )
    assigned = [word for word in words if re.fullmatch(r"[A-Z_]+=.*", word)]
    sent = dict(word.split("=", 1) for word in assigned)
    assert sent == {
        "OCX_TELEMETRY": "1",
        "OTEL_EXPORTER_OTLP_ENDPOINT": f"http://{port}",
    }, sent
    assert words[len(assigned) :] == ["ocx", "package", "pull", "$PKG_ASTRAL_SH_UV"], (
        words
    )
    assert text.count("telemetry/collector-send.sh") == 1, (
        "the page includes the send script once"
    )

    outputs = [
        body
        for language, _title, body in fences(text)
        if language == "text" and '"eventName"' in body
    ]
    assert len(outputs) == 1, outputs

    work = tmp_path / "work"
    (work / "otel-out").mkdir(parents=True)
    output = work / "otel-out" / "records.jsonl"

    def recipe(free_port: int, _unused: Path) -> str:
        return body.replace(port, f"127.0.0.1:{free_port}").replace(
            path, str(output).replace("\\", "/")
        )

    with otelcol.run_collector(tmp_path, build_config=recipe) as collector:
        env = {**sent, "OTEL_EXPORTER_OTLP_ENDPOINT": collector.endpoint, **DEADLINE}
        ocx.run("package", "pull", published_package.short, env_overrides=env)
        deadline = time.monotonic() + 30
        while not (output.exists() and output.read_text(encoding="utf-8").strip()):
            assert time.monotonic() < deadline, (
                f"no record in {output}:\n{collector.log_tail()}"
            )
            time.sleep(0.1)

    shell_fences = [
        text
        for language, _title, text in fences(page.read_text(encoding="utf-8"))
        if language in {"sh", "bash"} and "records.jsonl" in text and "ocx" not in text
    ]
    assert shell_fences, "the page shows no shell fence that reads records.jsonl"
    for fence in shell_fences:
        for line in [line for line in fence.splitlines() if "records.jsonl" in line]:
            done = subprocess.run(
                ["sh", "-c", line], cwd=work, capture_output=True, text=True, check=True
            )
            assert " ".join(done.stdout.split()) == " ".join(outputs[0].split()), (
                f"{line!r} printed {done.stdout!r}, the page shows {outputs[0]!r}"
            )


def test_join_queries(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> None:
    """The join guide's workflow fence and three SQL fences run over real collector output and keep a rerun apart.

    The canonicalization is two substitutions: the workflow fence's `${{ }}` expressions take the fixture
    values and its placeholder endpoint becomes the collector's, and the views fence reads
    `otel-out/records.jsonl`, which the test points at the collector's own output file, asserted to occur
    exactly once. Three armed commands run under GitHub's variables: attempt 1 installs a package with a
    dependency and then fails on a missing one, and attempt 2 of the same run id installs again.
    """
    page = REPO_ROOT / "website/src/content/docs/guides/telemetry-ci-join.mdx"
    views = fence_by_title(page, "join-views.sql")
    path = "otel-out/records.jsonl"
    assert views.count(path) == 1, views

    job = yaml.safe_load(fence_by_title(page, "workflow-env.yaml"))["jobs"]["build"]
    workflow_env = {name: str(value) for name, value in job["env"].items()}
    assert (
        workflow_env["OTEL_EXPORTER_OTLP_ENDPOINT"] == "https://collector.example:4318"
    ), workflow_env
    assert len(job["steps"]) == 1, job["steps"]

    def workflow_attributes(job_id: int) -> dict[str, str]:
        """The variable the workflow's first step writes to `$GITHUB_ENV`, with its expressions filled in."""
        values = {
            "job.check_run_id": str(job_id),
            "github.server_url": "https://github.com",
            "github.repository": "acme/app",
        }
        run = re.sub(
            r"\$\{\{\s*([\w.]+)\s*\}\}",
            lambda found: values[found.group(1)],
            job["steps"][0]["run"],
        )
        written = re.fullmatch(r'echo "([A-Z_]+)=(.*)" >> "\$GITHUB_ENV"', run.strip())
        assert written, run
        return {written.group(1): written.group(2)}

    root, _dep = package_with_dependency(ocx, unique_repo, tmp_path)
    missing = f"{ocx.registry}/{root.repo}:9.9.9"

    def github(attempt: int, job_id: int) -> dict[str, str]:
        return {
            **workflow_env,
            **workflow_attributes(job_id),
            "GITHUB_ACTIONS": "true",
            "GITHUB_RUN_ID": "4711",
            "GITHUB_RUN_ATTEMPT": str(attempt),
            "GITHUB_JOB": "build",
            **DEADLINE,
        }

    with otelcol.run_collector(tmp_path) as collector:
        endpoint = {"OTEL_EXPORTER_OTLP_ENDPOINT": collector.endpoint}
        ocx.run(
            "package",
            "install",
            root.short,
            env_overrides={**github(1, 901), **endpoint},
        )
        failed = ocx.run(
            "package",
            "install",
            missing,
            env_overrides={**github(1, 901), **endpoint},
            check=False,
        )
        assert failed.returncode == 79
        ocx.run(
            "package",
            "install",
            root.short,
            env_overrides={**github(2, 902), **endpoint},
        )
        _wait_for_requests(collector, 3)

    db = duckdb.connect()
    db.execute(views.replace(path, collector.output.as_posix()))

    def rows(title: str) -> list[tuple]:
        return db.execute(fence_by_title(page, title)).fetchall()

    runs = rows("runs-by-attempt.sql")
    repo = "https://github.com/acme/app"
    assert [r[:8] for r in runs] == [
        ("github", repo, "4711", 1, "build", "901", 2, 1),
        ("github", repo, "4711", 2, "build", "902", 1, 0),
    ], runs
    assert all(r[8] > 0 for r in runs), runs

    package = f"{ocx.registry}/{root.repo}"
    joined = rows("invocation-join.sql")
    first = [r for r in joined if r[1] == 1 and r[4] == 0]
    assert sorted(r[6] for r in first) == ["dependency", "root"], joined
    assert {r[5] for r in first if r[6] == "root"} == {package}, joined
    assert len({r[2] for r in first}) == 1, (
        "the two package rows of one command share one invocation id"
    )
    assert [r[5] for r in joined if r[4] == 79] == [None], (
        "a failure before resolve has a command and no package row"
    )
    rerun = [r for r in joined if r[1] == 2]
    assert [(r[6], r[8]) for r in rerun] == [("root", True)], rerun
    assert len({r[2] for r in joined if r[2]}) == 3, (
        "each command is its own invocation"
    )


def test_analyze_queries(
    ocx: OcxRunner, published_package: PackageInfo, tmp_path: Path
) -> None:
    """The analyze guide's four command queries return exact rows over a fixture session.

    The session is one install, ten pulls of the same package, nine dry-run cleans and one install of a
    tag that does not exist, so the counts are known: twenty successful commands, one failure with exit
    code 79. The nine cleans sit one under the percentile floor and the ten pulls exactly on it.
    """
    missing = f"{ocx.registry}/{published_package.repo}:9.9.9"
    with otelcol.run_collector(tmp_path) as collector:
        env = {
            "OCX_TELEMETRY": "1",
            "OTEL_EXPORTER_OTLP_ENDPOINT": collector.endpoint,
            **DEADLINE,
        }
        ocx.run("package", "install", published_package.short, env_overrides=env)
        for _ in range(10):
            ocx.run("package", "pull", published_package.short, env_overrides=env)
        for _ in range(9):
            ocx.run("clean", "--dry-run", env_overrides=env)
        failed = ocx.run("package", "install", missing, env_overrides=env, check=False)
        assert failed.returncode == 79
        _wait_for_requests(collector, 21)

    db = _load_views(ANALYZE, "views.sql", collector)

    def rows(title: str) -> list[tuple]:
        return db.execute(fence_by_title(ANALYZE, title)).fetchall()

    assert rows("top-commands.sql") == [
        ("package pull", 10),
        ("clean", 9),
        ("package install", 2),
    ]

    failures = rows("failure-rate.sql")
    assert [r[:3] for r in failures] == [(79, "package_not_found", 1)], failures
    assert failures[0][3] == pytest.approx(100 / 21, abs=0.05), failures

    durations = rows("duration-percentiles.sql")
    assert [(r[0], r[1]) for r in durations] == [("package pull", 10)], (
        "a group under ten samples is dropped and a group of exactly ten is kept"
    )
    raw = [
        row[0]
        for row in db.execute(
            "SELECT attr(attrs, 'sh.ocx.command.duration').doubleValue FROM records"
            " WHERE event = 'sh.ocx.command' AND str(attrs, 'sh.ocx.command.name') = 'package pull'"
        ).fetchall()
    ]
    assert len(raw) == 10, raw
    cuts = statistics.quantiles(raw, n=100, method="inclusive")
    _command, _n, p50, p95, longest = durations[0]
    assert p50 == pytest.approx(cuts[49], abs=0.001), (p50, cuts[49])
    assert p95 == pytest.approx(cuts[94], abs=0.001), (p95, cuts[94])
    assert longest == pytest.approx(max(raw), abs=0.001), (longest, max(raw))


def _with_removal_of_failed_root(source: Path, target: Path) -> None:
    """Copy `source` to `target` with a `removed` record added beside the first failing root package record.

    The failing-packages denominator must skip it, and no command here can produce one for a package
    that failed, so the record is the real failure record with its action and outcome rewritten.
    """
    lines = source.read_text(encoding="utf-8").splitlines()
    done = False
    for index, line in enumerate(lines):
        request = json.loads(line)
        for resource in request["resourceLogs"]:
            records = resource["scopeLogs"][0]["logRecords"]
            for record in list(records):
                values = {
                    a["key"]: a["value"].get("stringValue")
                    for a in record["attributes"]
                }
                if (
                    not done
                    and record["eventName"] == "sh.ocx.package"
                    and values.get("sh.ocx.package.outcome") == "failure"
                    and values.get("sh.ocx.package.role") == "root"
                ):
                    removal = copy.deepcopy(record)
                    for attribute in removal["attributes"]:
                        if attribute["key"] == "sh.ocx.package.action":
                            attribute["value"] = {"stringValue": "removed"}
                        if attribute["key"] == "sh.ocx.package.outcome":
                            attribute["value"] = {"stringValue": "success"}
                    removal["attributes"] = [
                        a for a in removal["attributes"] if a["key"] != "error.type"
                    ]
                    records.append(removal)
                    done = True
        lines[index] = json.dumps(request)
    assert done, "no failing root package record to copy a removal from"
    target.write_text("\n".join(lines) + "\n", encoding="utf-8")


def test_package_queries(ocx: OcxRunner, unique_repo: str, tmp_path: Path) -> None:
    """The package queries rank, fail and publish fixture packages by their exact rows.

    The listed package has five sources but three run ids: runs 1 to 3 of one repository, 1 and 2 of
    another. The rare package has five requests from four sources, so only a distinct count drops it,
    and one uninstall of it is a removal the usage query skips.
    An uninstall of the listed package in run 11 is a removal the publish query skips. Run 10 installs a
    root whose dependency fails verification, a failure the root filter drops. The csv fence names two repositories absent
    from the test registry, each replaced by a fixture repository and asserted to occur once.
    """
    page = ANALYZE
    root, dep = package_with_dependency(ocx, unique_repo, tmp_path)
    private = make_package(ocx, f"{unique_repo}_private", "1.0.0", tmp_path)
    rare = make_package(ocx, f"{unique_repo}_rare", "1.0.0", tmp_path)
    unsigned = unsigned_package_under_signing_policy(ocx, unique_repo, tmp_path)
    digest = fetch_platform_manifest_digest(ocx.registry, unsigned.repo, unsigned.tag)
    broken = make_package(
        ocx,
        f"{unique_repo}_broken",
        "1.0.0",
        tmp_path,
        dependencies=[
            {"identifier": f"{unsigned.fq}@{digest}", "visibility": "public"}
        ],
    )

    def ci(run_id: int, repository: str = "acme/app") -> dict[str, str]:
        return {
            "OCX_TELEMETRY": "1",
            "GITHUB_ACTIONS": "true",
            "GITHUB_RUN_ID": str(run_id),
            "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_JOB": "build",
            "OTEL_RESOURCE_ATTRIBUTES": f"vcs.repository.url.full=https://github.com/{repository}",
            **DEADLINE,
        }

    with otelcol.run_collector(tmp_path) as collector:
        endpoint = {"OTEL_EXPORTER_OTLP_ENDPOINT": collector.endpoint}

        def install(
            package: PackageInfo, run_id: int, repository: str = "acme/app"
        ) -> None:
            ocx.run(
                "package",
                "install",
                package.short,
                env_overrides={**ci(run_id, repository), **endpoint},
            )

        for run_id in (1, 2, 3):
            install(root, run_id)
        for run_id in (1, 2):
            install(root, run_id, "acme/web")
        for run_id in range(1, 6):
            install(private, run_id)
        for run_id in (6, 6, 7, 8, 9):
            install(rare, run_id)
        ocx.run("package", "uninstall", rare.short, env_overrides={**ci(6), **endpoint})
        ocx.run("package", "uninstall", root.short, env_overrides={**ci(11), **endpoint})
        failed = ocx.run(
            "package",
            "install",
            broken.short,
            env_overrides={**ci(10), **endpoint},
            check=False,
        )
        assert failed.returncode != 0
        _wait_for_requests(collector, 18)

    db = _load_views(page, "views.sql", collector)

    def rows(title: str) -> list[tuple]:
        return db.execute(fence_by_title(page, title)).fetchall()

    host = ocx.registry
    used = {r[0]: r[1:] for r in rows("top-packages.sql")}
    assert used == {
        f"{host}/{root.repo}": (5, 5, 1),
        f"{host}/{dep.repo}": (1, 0, 1),
        f"{host}/{private.repo}": (5, 5, 1),
        f"{host}/{rare.repo}": (5, 5, 1),
    }, "the uninstall of the rare package is not an event, a request or a fetch"

    dependency_failures = db.execute(
        "SELECT count(*) FROM records WHERE event = 'sh.ocx.package'"
        " AND str(attrs, 'sh.ocx.package.outcome') = 'failure'"
        " AND str(attrs, 'sh.ocx.package.role') <> 'root'"
    ).fetchone()
    assert dependency_failures and dependency_failures[0] >= 1, (
        "the fixture holds the dependency failure the filter drops"
    )

    broken_row = rows("failing-packages.sql")
    assert [r[:4] for r in broken_row] == [(f"{host}/{broken.repo}", 1, 1, 100.0)], (
        "the dependency's own failure record is filtered out by role = root"
    )
    assert broken_row[0][4], "the failure row names its error.type"

    removal_view = tmp_path / "with-removal.jsonl"
    _with_removal_of_failed_root(collector.output, removal_view)
    removal_db = duckdb.connect()
    removal_db.execute(
        fence_by_title(page, "views.sql").replace(VIEWS_PATH, removal_view.as_posix())
    )
    with_removal = removal_db.execute(
        fence_by_title(page, "failing-packages.sql")
    ).fetchall()
    assert [r[:4] for r in with_removal] == [(f"{host}/{broken.repo}", 1, 1, 100.0)], (
        "a removal record beside the failure is not a root record of the failure rate"
    )

    csv = fence_by_title(page, "public-namespaces.csv")
    listed = {
        "ocx.sh/astral-sh/uv": f"{host}/{root.repo}",
        "ocx.sh/ripgrep/ripgrep": f"{host}/{rare.repo}",
    }
    for name, replacement in listed.items():
        assert csv.count(name) == 1, csv
        csv = csv.replace(name, replacement)
    names = tmp_path / "public-namespaces.csv"
    names.write_text(csv + "\n", encoding="utf-8")
    publish = fence_by_title(page, "publish-packages.sql")
    assert publish.count("'public-namespaces.csv'") == 1, publish
    published = db.execute(
        publish.replace("'public-namespaces.csv'", f"'{names.as_posix()}'")
    ).fetchall()
    assert published == [("_private", 5, 5), (f"{host}/{root.repo}", 5, 5)], (
        "the listed package counts five sources across two repositories that share run ids, its uninstall in a sixth run adds neither a request nor a source, the private one"
        " collapses, and the rare package, with five requests from four sources, is dropped"
    )
