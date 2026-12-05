# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Contract-level checks of the usage telemetry, read on the wire.

Each test reads what a capture OTLP collector received, so it proves what
leaves the machine rather than what ocx meant to build. Every "nothing is
present" assertion carries a positive control in the same test.
``OcxRunner`` builds its environment from scratch, so no ambient ``OTEL_*``,
``OCX_TELEMETRY*``, ``DO_NOT_TRACK`` or ``CI`` reaches the child. Setup
commands run unarmed.
"""

from __future__ import annotations

import getpass
import json
import re
import subprocess
import sys
import uuid
from collections.abc import Iterator
from http.client import HTTPMessage
from pathlib import Path
from typing import Any, NamedTuple
from urllib.parse import parse_qs, urlsplit

import pytest
from opentelemetry.proto.collector.logs.v1 import logs_service_pb2
from opentelemetry.proto.common.v1 import common_pb2
from opentelemetry.proto.logs.v1 import logs_pb2

from src.helpers import make_package
from src.otlp_fixture import LOGS_PATH, OtlpCollector, Recorded, flatten
from src.runner import OcxRunner
from src.telemetry_helpers import (
    armed,
    package_with_dependency,
    unsigned_package_under_signing_policy,
)

pytestmark = pytest.mark.command("install", "uninstall", "about", "update")

REPO_ROOT = Path(__file__).resolve().parents[2]
TELEMETRY_DOC = REPO_ROOT / "website/src/content/docs/reference/telemetry.md"

PACKAGE = "sh.ocx.package"
COMMAND = "sh.ocx.command"
EVENT_GROUP = {"command": COMMAND, "package": PACKAGE}

INFO_SEVERITY_NUMBER = 9
SCHEMA_URL = "https://opentelemetry.io/schemas/1.45.0"
GITHUB_ENV = {
    "GITHUB_ACTIONS": "true",
    "GITHUB_RUN_ID": "11",
    "GITHUB_JOB": "build",
    "GITHUB_RUN_ATTEMPT": "2",
}
TRACE_ID = "0af7651916cd43dd8448eb211c80319c"
SPAN_ID = "b7ad6b7169203331"
TRACE_CONTEXT = {
    "TRACEPARENT": f"00-{TRACE_ID}-{SPAN_ID}-01",
    "TRACESTATE": "vendor=opaque",
    "BAGGAGE": "userId=sentinelbaggageuser",
}
GITLAB_ENV = {
    "GITLAB_CI": "true",
    "CI_PIPELINE_ID": "21",
    "CI_JOB_ID": "22",
    "CI_JOB_NAME": "test",
    "CI_JOB_RETRY_COUNT": "1",
}


class Documented(NamedTuple):
    type: str  # first word of the Type cell: string, int, bool or double
    presence: str


# A decoded AnyValue is a native Python value; bool is a subclass of int, so compare exact types.
WIRE_TYPES: dict[str, type] = {"string": str, "int": int, "bool": bool, "double": float}


def documented_fields() -> dict[str, dict[str, Documented]]:
    """``{group: {key: Documented}}`` from the ``{#fields}`` section of telemetry.md."""
    text = TELEMETRY_DOC.read_text(encoding="utf-8")
    start = text.index("{#fields}")
    end = text.find("\n## ", start)
    section = text[start : end if end != -1 else len(text)]
    groups: dict[str, dict[str, Documented]] = {}
    group: str | None = None
    type_col = presence_col = 0
    for line in section.splitlines():
        if heading := re.match(r"###\s.*\{#fields-(\w+)\}", line):
            group = heading.group(1)
            groups[group] = {}
        elif group and line.startswith("|"):
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            if cells[0] == "Key":
                type_col, presence_col = cells.index("Type"), cells.index("Presence")
            elif key := re.fullmatch(r"`([^`]+)`", cells[0]):
                kind = re.match(r"[a-z]+", cells[type_col])
                assert kind and kind.group() in WIRE_TYPES, (
                    key.group(1),
                    cells[type_col],
                )
                groups[group][key.group(1)] = Documented(
                    kind.group(), cells[presence_col]
                )
    return groups


def documented_schema_version() -> int:
    """The int the ``sh.ocx.schema.version`` row of the Schema table documents."""
    text = TELEMETRY_DOC.read_text(encoding="utf-8")
    assert re.search(r"\|\s*Version key\s*\|[^|\n]*`sh\.ocx\.schema\.version`", text)
    value = re.search(r"^\|\s*Version\s*\|\s*`(\d+)`\s*\|", text, re.MULTILINE)
    assert value, "the Schema table has no Version row"
    return int(value.group(1))


def documented_mapping_keys() -> list[str]:
    """Telemetry keys of the ``{#execution-record-keys}`` table, in page order."""
    text = TELEMETRY_DOC.read_text(encoding="utf-8")
    start = text.index("{#execution-record-keys}")
    end = text.find("\n## ", start)
    section = text[start : end if end != -1 else len(text)]
    keys = []
    for line in section.splitlines():
        cell = line.strip().strip("|").split("|")[0].strip()
        if line.startswith("|") and (key := re.fullmatch(r"`([^`]+)`", cell)):
            keys.append(key.group(1))
    return keys


def type_mismatches(
    documented: dict[str, Documented], records: list[dict[str, Any]]
) -> list[str]:
    """Keys whose wire value is not of the documented type."""
    return [
        f"{key}: documented {documented[key].type}, sent {type(value).__name__}"
        for keys in records
        for key, value in keys.items()
        if key in documented and type(value) is not WIRE_TYPES[documented[key].type]
    ]


def raw_leaks(requests: list[Recorded], needles: list[str]) -> list[str]:
    """Needles found in the raw bytes of a request: the body and every header but the operator's own.

    Grepping the bytes, not ``flatten``'s view, so a field the decoder drops or has not met yet is
    still searched. ``authorization`` is skipped because the test sets it on purpose.
    """
    leaks = []
    for request in requests:
        headers = "\n".join(
            f"{name}: {value}"
            for name, value in request.headers.items()
            if name.lower() != "authorization"
        )
        haystack = request.body + headers.encode("utf-8")
        leaks += [
            f"{needle!r} in {request.path}"
            for needle in needles
            if needle.encode() in haystack
        ]
    return leaks


def strings_of(value: Any) -> Iterator[str]:
    if isinstance(value, str):
        yield value
    elif isinstance(value, list):
        for item in value:
            yield from strings_of(item)
    elif isinstance(value, dict):
        for key, item in value.items():
            yield from strings_of(key)
            yield from strings_of(item)


def wire_strings(export: dict[str, Any]) -> list[str]:
    """Every string a capture carries: resource, scope, event names, record attributes and bodies."""
    found = list(strings_of(export["resource"])) + list(strings_of(export["scope"]))
    for record in export["records"]:
        found.append(record["event_name"])
        found.extend(strings_of(record["attributes"]))
        found.extend(strings_of(record["body"]))
    return found


# --------------------------------------------------------------------------- #
# The documented field tables are the wire
# --------------------------------------------------------------------------- #


def test_wire_keys_match_documented_field_table(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, otlp_collector: OtlpCollector
) -> None:
    table = documented_fields()
    assert set(table) == {"resource", "command", "package"}, sorted(table)
    always = {
        g: {k for k, field in rows.items() if field.presence.startswith("always")}
        for g, rows in table.items()
    }
    assert all(always.values()), always

    root, _dep = package_with_dependency(ocx, unique_repo, tmp_path)
    missing = f"{ocx.registry}/{root.repo}:9.9.9"

    def run(*args: str, env: dict[str, str] | None = None, check: bool = True) -> int:
        proc = ocx.run(
            *args, env_overrides=armed(otlp_collector, **(env or {})), check=check
        )
        return proc.returncode

    run(
        "package", "install", root.short, env={**GITHUB_ENV, **TRACE_CONTEXT}
    )  # fetched root + dependency, GitHub ids, an inherited trace context
    run("package", "install", root.short)  # cached: store_hit true
    assert run("package", "install", missing, check=False) == 79  # error.type
    run("package", "uninstall", root.short)  # removed
    run("about", env=GITLAB_ENV)  # GitLab ids, including the task run id
    unsigned = unsigned_package_under_signing_policy(ocx, unique_repo, tmp_path)
    assert run("package", "install", unsigned.short, check=False) != 0  # outcome=failure

    exports = otlp_collector.exports
    assert len(exports) == 6
    commands = [
        r["attributes"]
        for e in exports
        for r in e["records"]
        if r["event_name"] == COMMAND
    ]
    packages = [
        r["attributes"]
        for e in exports
        for r in e["records"]
        if r["event_name"] == PACKAGE
    ]
    assert len(commands) == 6 and len(packages) == 5, (len(commands), len(packages))
    assert raw_leaks(
        otlp_collector.log_posts, [TRACE_ID, SPAN_ID, "sentinelbaggageuser", "vendor=opaque"]
    ) == [], "an inherited trace context reached the wire"
    failed = [p for p in packages if p["sh.ocx.package.outcome"] == "failure"]
    assert len(failed) == 1 and "error.type" in failed[0], failed
    assert all("error.type" not in p for p in packages if p not in failed)
    assert all(
        r["event_name"] for e in exports for r in e["records"]
    )  # event_name set on every record
    # One resource, one scope, and nothing in the fields the schema leaves empty.
    for export in exports:
        assert (export["resource_logs"], export["scope_logs"]) == (1, 1)
        for record in export["records"]:
            assert record["body"] is None, record["body"]
            # A real result: the first run inherited a valid TRACEPARENT and BAGGAGE.
            assert not record["trace_id"].strip("0"), record["trace_id"]
            assert not record["span_id"].strip("0"), record["span_id"]
            assert record["severity_number"] == INFO_SEVERITY_NUMBER

    captures = {
        "resource": [e["resource"] for e in exports],
        "command": commands,
        "package": packages,
    }
    for group, records in captures.items():
        observed: set[str] = set()
        for keys in records:
            assert set(keys) <= set(table[group]), (
                f"undocumented {group} keys: {set(keys) - set(table[group])}"
            )
            assert always[group] <= set(keys), (
                f"missing always-present {group} keys: {always[group] - set(keys)}"
            )
            observed |= set(keys)
        assert type_mismatches(table[group], records) == []
        expected = set(table[group])
        if group == "resource" and sys.platform == "win32":
            expected.discard("process.parent_pid")
        assert observed == expected, (
            f"documented {group} keys never sent: {expected - observed}"
        )


def test_invocation_identity_and_package_key(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, otlp_collector: OtlpCollector
) -> None:
    root, dep = package_with_dependency(ocx, unique_repo, tmp_path)

    for _ in range(2):
        ocx.run("package", "install", root.short, env_overrides=armed(otlp_collector))
        ocx.run("package", "uninstall", root.short, env_overrides=armed(otlp_collector))

    first, second = otlp_collector.exports[0], otlp_collector.exports[2]
    ids = [
        first["resource"]["service.instance.id"],
        second["resource"]["service.instance.id"],
    ]
    assert len({*ids}) == 2, ids  # one id per process
    for instance_id in ids:
        assert uuid.UUID(instance_id).version == 4 and instance_id == str(
            uuid.UUID(instance_id)
        )
    for export in (first, second):
        # command and package records share the request's one resource, and so its id
        assert export["resource_logs"] == 1
        assert export["resource"]["sh.ocx.schema.version"] == documented_schema_version()
        assert export["resource_schema_url"] == export["scope_schema_url"] == SCHEMA_URL
        packages = [
            r["attributes"] for r in export["records"] if r["event_name"] == PACKAGE
        ]
        assert packages, export["records"]
        assert {p["sh.ocx.package.repository_url"] for p in packages} <= {
            f"{ocx.registry}/{root.repo}",
            f"{ocx.registry}/{dep.repo}",
        }
        for package in packages:
            assert package["sh.ocx.package.outcome"] == "success"
            qualifiers = parse_qs(urlsplit(package["artifact.purl"]).query)
            assert qualifiers["repository_url"] == [
                package["sh.ocx.package.repository_url"]
            ]


# --------------------------------------------------------------------------- #
# Never collected
# --------------------------------------------------------------------------- #


def test_execution_record_mapping_names_documented_keys() -> None:
    fields = documented_fields()
    known = {key for group in fields.values() for key in group}
    mapped = documented_mapping_keys()
    assert len(mapped) == 9, mapped
    assert len(set(mapped)) == len(mapped), mapped
    assert [key for key in mapped if key not in known] == []


def test_never_collected(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, otlp_collector: OtlpCollector
) -> None:
    pkg = make_package(ocx, f"{unique_repo}_nc", "1.0.0", tmp_path)
    workdir = tmp_path / "SENTINELCWD"
    workdir.mkdir()
    env = {
        **ocx.env,
        **armed(
            otlp_collector,
            OTEL_EXPORTER_OTLP_HEADERS="authorization=Bearer SENTINELTOKEN",
        ),
        "SENTINEL_ENV_VAR": "sentinelenvvalue",
        **TRACE_CONTEXT,
    }

    def run(*args: str) -> None:
        subprocess.run(
            [str(ocx.binary), "--format", "json", *args],
            cwd=workdir,
            env=env,
            capture_output=True,
            encoding="utf-8",
            stdin=subprocess.DEVNULL,
            check=False,
        )

    run("package", "install", pkg.short)  # rich capture: a package record
    run(
        "package", "install", f"{ocx.registry}/{pkg.repo}:sentinelargvtag"
    )  # argv value, failing command

    exports = otlp_collector.exports
    assert len(exports) == 2
    assert any(
        r["event_name"] == PACKAGE for r in exports[0]["records"]
    )  # control: the rich one
    found = [s for e in exports for s in wire_strings(e)]
    assert len(found) > 20
    assert len(otlp_collector.log_posts) == 2  # control: the raw grep has bytes to read

    for export in exports:
        keys = set(export["resource"]) | {
            k for r in export["records"] for k in r["attributes"]
        }
        assert not {k for k in keys if k.startswith("telemetry.sdk")}, keys
    banned = [
        "SENTINELCWD",
        "sentinelargvtag",
        "sentinelenvvalue",
        "SENTINEL_ENV_VAR",
        "SENTINELTOKEN",
        TRACE_ID,
        SPAN_ID,
        "sentinelbaggageuser",
        str(tmp_path),
        str(tmp_path.resolve()),
        str(ocx.ocx_home),
    ]
    assert raw_leaks(otlp_collector.log_posts, banned) == []
    for value in found:
        for needle in banned:
            assert needle not in value, f"{needle!r} leaked in {value!r}"
        assert value != getpass.getuser(), f"user name leaked in {value!r}"
        assert not value.startswith("/") or value == "/", (
            f"a file path leaked: {value!r}"
        )


def test_raw_grep_sees_what_decoding_drops() -> None:
    """Positive control: a canary in a header or in a scope attribute, neither of which `flatten` keeps."""
    canary = "SENTINELCANARY"
    scope = common_pb2.InstrumentationScope(
        name="ocx",
        attributes=[
            common_pb2.KeyValue(key="k", value=common_pb2.AnyValue(string_value=canary))
        ],
    )
    request = logs_service_pb2.ExportLogsServiceRequest(
        resource_logs=[
            logs_pb2.ResourceLogs(scope_logs=[logs_pb2.ScopeLogs(scope=scope)])
        ]
    )
    clean = logs_service_pb2.ExportLogsServiceRequest().SerializeToString()
    in_header = HTTPMessage()
    in_header["X-Canary"] = canary
    in_body = Recorded("POST", LOGS_PATH, HTTPMessage(), request.SerializeToString())
    in_headers = Recorded("POST", LOGS_PATH, in_header, clean)
    operator = HTTPMessage()
    operator["Authorization"] = canary

    assert len(raw_leaks([in_body], [canary])) == 1
    assert len(raw_leaks([in_headers], [canary])) == 1
    assert raw_leaks([Recorded("POST", LOGS_PATH, operator, clean)], [canary]) == []
    assert not [s for s in wire_strings(flatten(request)) if canary in s], (
        "the decoded view must not see it, or this control proves nothing"
    )


def test_a_failing_install_sends_no_argv_text_in_a_package_record(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, otlp_collector: OtlpCollector
) -> None:
    canary = "sentinelrepositorycanary"

    def run(*args: str) -> None:
        ocx.run(*args, env_overrides=armed(otlp_collector), check=False)

    run("package", "install", f"{ocx.registry}/{canary}:1.0.0")  # unresolved: argv text only
    unsigned = unsigned_package_under_signing_policy(ocx, unique_repo, tmp_path)
    run("package", "install", unsigned.short)  # control: a resolved failure names its repository

    unresolved, resolved = otlp_collector.exports
    assert [r["event_name"] for r in unresolved["records"]] == [COMMAND]
    assert PACKAGE in [r["event_name"] for r in resolved["records"]]
    posts = otlp_collector.log_posts
    assert len(posts) == 2
    assert raw_leaks(posts, [canary]) == []
    assert raw_leaks(posts[1:], [unsigned.repo]) != [], "control: the grep finds a repository"


# --------------------------------------------------------------------------- #
# The debug line is the wire
# --------------------------------------------------------------------------- #


def test_debug_line_matches_wire(
    ocx: OcxRunner, unique_repo: str, tmp_path: Path, otlp_collector: OtlpCollector
) -> None:
    root, _dep = package_with_dependency(ocx, unique_repo, tmp_path)

    proc = ocx.run(
        "package",
        "install",
        root.short,
        log_level="debug",
        env_overrides=armed(otlp_collector, **GITHUB_ENV),
    )

    lines = [ln for ln in proc.stderr.splitlines() if "telemetry payload " in ln]
    assert len(lines) == 1, proc.stderr
    debug = json.loads(lines[0].split("telemetry payload ", 1)[1])
    (export,) = otlp_collector.exports
    assert len(export["records"]) >= 3  # control: command record plus two packages
    assert debug["resource"] == export["resource"]
    assert debug["scope"] == export["scope"]
    assert [(r["event_name"], r["attributes"]) for r in debug["records"]] == [
        (r["event_name"], r["attributes"]) for r in export["records"]
    ]
    assert [r["severity"] for r in debug["records"]] == [
        r["severity_text"] for r in export["records"]
    ]
