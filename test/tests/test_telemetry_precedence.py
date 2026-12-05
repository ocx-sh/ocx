# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The OCX Authors
"""Acceptance tests for telemetry opt-outs, destination precedence and the managed tier.

Specs: system_design_otel_telemetry.md § 3.1 to § 3.3 and the CI behaviour. The "sends nothing"
rows of the opt-out and switch tests assert on a home no armed run has touched, so the
control is `test_arming_sends_one_request_and_writes_the_id[env|config]` on a home of its
own; every other "sends nothing" assertion carries its control in the same test.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from collections.abc import Iterator
from pathlib import Path

import pytest

from src.helpers import push_managed_config
from src.otlp_fixture import LOGS_PATH, OtlpCollector, serve_collector
from src.runner import OcxRunner, PackageInfo
from src.telemetry_helpers import (
    DELIVERY_TIMEOUT_LINE,
    DELIVERY_TIMEOUT_MS,
    armed,
    write_config,
)

pytestmark = pytest.mark.command("install", "package_pull")

COMMAND_EVENT = "sh.ocx.command"


@pytest.fixture()
def collector_b() -> Iterator[OtlpCollector]:
    with serve_collector("ok") as collector:
        yield collector
    collector.assert_no_decode_failures()


def _config_armed(ocx: OcxRunner, collector: OtlpCollector) -> dict[str, str]:
    write_config(
        ocx,
        f'[telemetry]\nenabled = true\nendpoint = "{collector.endpoint}"\n'
        + DELIVERY_TIMEOUT_LINE,
    )
    return {}


def _install(
    ocx: OcxRunner, pkg: PackageInfo, env: dict[str, str], *flags: str
) -> subprocess.CompletedProcess[str]:
    return ocx.run(*flags, "package", "install", pkg.short, env_overrides=env)


def _warnings(result: subprocess.CompletedProcess[str]) -> list[str]:
    return [line for line in result.stderr.splitlines() if line.startswith("warning:")]


# --- each opt-out wins -----------------------------------------------

OPT_OUTS = [
    pytest.param({"DO_NOT_TRACK": "1"}, (), id="do-not-track"),
    pytest.param({"OTEL_SDK_DISABLED": "true"}, (), id="otel-sdk-disabled"),
    pytest.param({"OTEL_LOGS_EXPORTER": "none"}, (), id="otel-logs-exporter-none"),
    pytest.param({}, ("--offline",), id="offline-flag"),
    pytest.param({"OCX_OFFLINE": "1"}, (), id="offline-env"),
]


def _telemetry_state(ocx: OcxRunner) -> Path:
    """Where an armed run with a destination writes its installation id."""
    return ocx.ocx_home / "state" / "telemetry"


def _arm(ocx: OcxRunner, collector: OtlpCollector, arming: str) -> dict[str, str]:
    return armed(collector) if arming == "env" else _config_armed(ocx, collector)


@pytest.mark.parametrize("arming", ["env", "config"])
def test_arming_sends_one_request_and_writes_the_id(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    arming: str,
) -> None:
    """control for the opt-out rows: the same home, armed the same way and not opted out, sends."""
    env = _arm(ocx, otlp_collector, arming)
    assert not _telemetry_state(ocx).exists()

    _install(ocx, published_package, env)

    assert len(otlp_collector.requests) == 1
    assert len(otlp_collector.log_posts) == 1
    assert _telemetry_state(ocx).is_dir(), "the id the opt-out rows must not leave"


@pytest.mark.parametrize("arming", ["env", "config"])
@pytest.mark.parametrize(("opt_out", "flags"), OPT_OUTS)
def test_opt_out_beats_arming(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    arming: str,
    opt_out: dict[str, str],
    flags: tuple[str, ...],
) -> None:
    """each opt-out silences a run armed by the switch or by `[telemetry] enabled`, on a home no armed run has touched."""
    # Warm the store, unarmed, so the offline rows install the same package.
    _install(ocx, published_package, {})
    env = _arm(ocx, otlp_collector, arming)
    assert not _telemetry_state(ocx).exists()

    result = _install(ocx, published_package, {**env, **opt_out}, *flags)

    assert result.returncode == 0
    assert len(otlp_collector.requests) == 0, "the opt-out run sent a request"
    assert not _telemetry_state(ocx).exists(), "the opt-out run wrote telemetry state"


@pytest.mark.parametrize("value", ["2", "banana"])
def test_unrecognised_do_not_track_is_an_opt_out_with_one_warning(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    value: str,
) -> None:
    """a `DO_NOT_TRACK` that is not a boolean turns an armed run off, naming the variable and never the value.

    The control is `test_arming_sends_one_request_and_writes_the_id[env]`, on a home of its own.
    """
    _install(ocx, published_package, {})

    unarmed = _install(ocx, published_package, {"DO_NOT_TRACK": value})
    assert _warnings(unarmed) == [], "a run that never asked for telemetry stays silent"

    result = _install(ocx, published_package, {**armed(otlp_collector), "DO_NOT_TRACK": value})

    assert result.returncode == 0
    assert len(otlp_collector.requests) == 0
    assert not _telemetry_state(ocx).exists()
    assert _warnings(result) == [
        "warning: telemetry is off: DO_NOT_TRACK is set to a value that is not a boolean; it is read as an opt-out"
    ], result.stderr
    assert f"DO_NOT_TRACK={value}" not in result.stderr


def test_unrecognised_do_not_track_is_silent_under_an_explicit_switch_off(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`OCX_TELEMETRY=0` decides the run before `DO_NOT_TRACK` is read, so the opt-out is not announced.

    The control is the same file and `DO_NOT_TRACK` without the switch, which warns once
    (`test_unrecognised_do_not_track_warns_when_the_file_arms`).
    """
    _config_armed(ocx, otlp_collector)

    result = _install(
        ocx, published_package, {"OCX_TELEMETRY": "0", "DO_NOT_TRACK": "banana"}
    )

    assert result.returncode == 0
    assert _warnings(result) == [], result.stderr
    assert otlp_collector.requests == []
    assert not _telemetry_state(ocx).exists()


def test_unrecognised_do_not_track_warns_when_the_file_arms(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`[telemetry] enabled = true` with no switch asks for export, so an unrecognised `DO_NOT_TRACK` is announced once."""
    _config_armed(ocx, otlp_collector)

    result = _install(ocx, published_package, {"DO_NOT_TRACK": "banana"})

    assert result.returncode == 0
    assert otlp_collector.requests == []
    assert _warnings(result) == [
        "warning: telemetry is off: DO_NOT_TRACK is set to a value that is not a boolean; it is read as an opt-out"
    ], result.stderr


@pytest.mark.parametrize("value", ["banana", "2"])
def test_a_non_boolean_otel_sdk_disabled_warns_once_and_only_when_armed(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    value: str,
) -> None:
    """`OTEL_SDK_DISABLED` is read as a boolean by the gate alone: unarmed it is silent, armed it warns once and the run still sends.

    The value is never echoed.
    """
    _install(ocx, published_package, {})

    unarmed = _install(ocx, published_package, {"OTEL_SDK_DISABLED": value})
    assert _warnings(unarmed) == [], unarmed.stderr
    assert otlp_collector.requests == []

    result = _install(
        ocx, published_package, {**armed(otlp_collector), "OTEL_SDK_DISABLED": value}
    )

    assert result.returncode == 0
    assert _warnings(result) == [
        "warning: telemetry ignores OTEL_SDK_DISABLED: it is not a boolean; set it to true to turn telemetry off, or unset it"
    ], result.stderr
    assert len(otlp_collector.log_posts) == 1, "the run still sends"
    assert "banana" not in result.stderr


# --- OCX_TELEMETRY=log -----------------------------------------------

INSTALLATION_ID = "app.installation.id"


def _log_env(collector: OtlpCollector, **extra: str) -> dict[str, str]:
    """`log` with a collector named: the destination is read by nobody, so it must see no request."""
    return {**armed(collector), "OCX_TELEMETRY": "log", **extra}


def _printed(result: subprocess.CompletedProcess[str]) -> dict[str, object]:
    """The payload line: the last line `ocx` wrote to stderr."""
    lines = result.stderr.splitlines()
    assert lines, "nothing on stderr"
    return json.loads(lines[-1])


def test_log_prints_the_payload_and_opens_no_connection(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`OCX_TELEMETRY=log` prints the one payload line last on stderr, sends nothing and writes no id.

    The control is `test_arming_sends_one_request_and_writes_the_id[env]`: the same environment with
    `1` reaches the collector.
    """
    result = _install(ocx, published_package, _log_env(otlp_collector))

    assert result.returncode == 0, result.stderr
    assert otlp_collector.requests == [], "log mode opened a connection"
    document = _printed(result)
    assert document["records"], document
    assert INSTALLATION_ID not in document["resource"]
    assert not _telemetry_state(ocx).exists(), "log mode wrote telemetry state"


def test_log_prints_what_the_armed_run_would_send(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """the printed document carries the same records, as the command and package events, a sending run exports."""
    _install(ocx, published_package, {})
    printed = _printed(_install(ocx, published_package, _log_env(otlp_collector)))

    _install(ocx, published_package, armed(otlp_collector))
    (export,) = otlp_collector.exports

    names = [record["event_name"] for record in printed["records"]]
    assert names == [record["event_name"] for record in export["records"]], names
    assert COMMAND_EVENT in names


def test_log_in_ci_prints_without_an_id(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """CI never stops the print, and a CI run carries no installation id either way."""
    result = _install(ocx, published_package, _log_env(otlp_collector, CI="true"))

    assert result.returncode == 0, result.stderr
    assert otlp_collector.requests == []
    document = _printed(result)
    assert INSTALLATION_ID not in document["resource"]
    assert not _telemetry_state(ocx).exists()


def test_log_under_exec_prints_nothing(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`package exec` is a never-send command, so `log` prints nothing for it.

    The control is the install of the same package under the same environment, which prints.
    """
    env = _log_env(otlp_collector)
    control = _install(ocx, published_package, env)
    assert _printed(control)["records"], "control: an install prints"

    result = ocx.run(
        "package",
        "exec",
        published_package.short,
        "--",
        sys.executable,
        "-c",
        "pass",
        format=None,
        env_overrides=env,
    )

    assert result.returncode == 0, result.stderr
    assert COMMAND_EVENT not in result.stderr
    assert _warnings(result) == [], "a never-send command never reaches the gate, so it owes no line"
    assert otlp_collector.requests == []


LOG_OFF_CAUSES = [
    pytest.param({"DO_NOT_TRACK": "1"}, (), "DO_NOT_TRACK is set", id="do-not-track"),
    pytest.param(
        {"OTEL_SDK_DISABLED": "true"}, (), "OTEL_SDK_DISABLED is set", id="otel-sdk-disabled"
    ),
    pytest.param(
        {"OTEL_LOGS_EXPORTER": "none"},
        (),
        "OTEL_LOGS_EXPORTER is none",
        id="otel-logs-exporter-none",
    ),
    pytest.param({}, ("--offline",), "the run is offline", id="offline-flag"),
    pytest.param({"OCX_OFFLINE": "1"}, (), "the run is offline", id="offline-env"),
]


@pytest.mark.parametrize(("opt_out", "flags", "cause"), LOG_OFF_CAUSES)
def test_an_opt_out_beats_log_and_says_why_nothing_is_printed(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    opt_out: dict[str, str],
    flags: tuple[str, ...],
    cause: str,
) -> None:
    """every opt-out silences `log` too: no payload is printed, nothing is written, and one warning names the source."""
    _install(ocx, published_package, {})
    control = _install(ocx, published_package, _log_env(otlp_collector))
    assert _printed(control)["records"], "control: the same environment prints"

    result = _install(ocx, published_package, {**_log_env(otlp_collector), **opt_out}, *flags)

    assert result.returncode == 0, result.stderr
    assert COMMAND_EVENT not in result.stderr
    assert _warnings(result) == [
        f"warning: telemetry is off: {cause}, so OCX_TELEMETRY=log prints nothing"
    ], result.stderr
    assert otlp_collector.requests == []
    assert not _telemetry_state(ocx).exists()


def test_log_under_an_unrecognised_do_not_track_keeps_its_one_warning(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """the unrecognised-`DO_NOT_TRACK` warning already says why, so `log` adds no second line."""
    control = _install(ocx, published_package, _log_env(otlp_collector))
    assert _printed(control)["records"], "control: the same environment prints"

    result = _install(
        ocx, published_package, _log_env(otlp_collector, DO_NOT_TRACK="banana")
    )

    assert result.returncode == 0, result.stderr
    assert COMMAND_EVENT not in result.stderr
    assert _warnings(result) == [
        "warning: telemetry is off: DO_NOT_TRACK is set to a value that is not a boolean; it is read as an opt-out"
    ], result.stderr


def test_log_is_not_trimmed(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """` log ` is not a spelling of `log`: off, with the one invalid-switch warning and nothing printed."""
    result = _install(ocx, published_package, _log_env(otlp_collector, OCX_TELEMETRY=" log "))

    assert result.returncode == 0, result.stderr
    assert COMMAND_EVENT not in result.stderr
    assert otlp_collector.requests == []
    assert _warnings(result) == [
        "warning: telemetry is off: OCX_TELEMETRY is not a recognised value; set it to true, false or log, or unset it"
    ], result.stderr


@pytest.mark.parametrize("value", ["0", "maybe"])
def test_switch_off_or_invalid_beats_config_arming(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    value: str,
) -> None:
    """`OCX_TELEMETRY=0` and an unrecognized value both silence `[telemetry] enabled = true`.

    The control is `test_arming_sends_one_request_and_writes_the_id[config]`, on a home of its own.
    """
    _config_armed(ocx, otlp_collector)

    result = _install(ocx, published_package, {"OCX_TELEMETRY": value})

    assert result.returncode == 0
    assert len(otlp_collector.requests) == 0
    assert not _telemetry_state(ocx).exists()
    warnings = _warnings(result)
    if value == "maybe":
        assert len(warnings) == 1, result.stderr
        assert "OCX_TELEMETRY" in warnings[0]
        assert "maybe" not in result.stderr
    else:
        assert warnings == []


# --- destination precedence ------------------------------------------


def test_a_later_endpoint_layer_drops_headers_of_earlier_layers(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    tmp_path: Path,
) -> None:
    """user-config headers never ride along to an endpoint another layer chose."""
    headers = '[telemetry]\nheaders = { authorization = "Bearer u" }\n'
    overlay = tmp_path / "overlay.toml"

    # Control: headers and endpoint from one layer reach the wire.
    write_config(
        ocx,
        headers + f'endpoint = "{otlp_collector.endpoint}"\n' + DELIVERY_TIMEOUT_LINE,
    )
    overlay.write_text("[telemetry]\nenabled = true\n", encoding="utf-8")
    _install(ocx, published_package, {"OCX_CONFIG": str(overlay)})
    assert otlp_collector.log_posts[0].headers["authorization"] == "Bearer u"

    write_config(ocx, headers)
    overlay.write_text(
        f'[telemetry]\nenabled = true\nendpoint = "{otlp_collector.endpoint}"\n'
        + DELIVERY_TIMEOUT_LINE,
        encoding="utf-8",
    )
    _install(ocx, published_package, {"OCX_CONFIG": str(overlay)})

    assert len(otlp_collector.log_posts) == 2
    assert otlp_collector.log_posts[1].headers["authorization"] is None


def test_config_endpoint_beats_otel_endpoint(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    collector_b: OtlpCollector,
) -> None:
    """`[telemetry].endpoint` wins over `OTEL_EXPORTER_OTLP_ENDPOINT`, which serves alone otherwise."""
    otel_b = {
        "OTEL_EXPORTER_OTLP_ENDPOINT": collector_b.endpoint,
        "OTEL_EXPORTER_OTLP_TIMEOUT": str(DELIVERY_TIMEOUT_MS),
    }
    _config_armed(ocx, otlp_collector)

    _install(ocx, published_package, otel_b)
    assert len(otlp_collector.log_posts) == 1
    assert collector_b.requests == []

    write_config(ocx, "[telemetry]\nenabled = true\n")
    _install(ocx, published_package, otel_b)
    assert len(collector_b.log_posts) == 1
    assert len(otlp_collector.requests) == 1


def test_ambient_otel_headers_do_not_follow_a_config_endpoint(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    collector_b: OtlpCollector,
) -> None:
    """with `[telemetry].endpoint` A selected, `OTEL_EXPORTER_OTLP_HEADERS` reaches nobody."""
    otel = {
        "OTEL_EXPORTER_OTLP_ENDPOINT": collector_b.endpoint,
        "OTEL_EXPORTER_OTLP_HEADERS": "x-otel=1",
        "OTEL_EXPORTER_OTLP_TIMEOUT": str(DELIVERY_TIMEOUT_MS),
    }
    _config_armed(ocx, otlp_collector)
    _install(ocx, published_package, otel)
    assert len(otlp_collector.log_posts) == 1
    assert otlp_collector.log_posts[0].headers["x-otel"] is None

    write_config(ocx, "[telemetry]\nenabled = true\n")
    _install(ocx, published_package, otel)
    assert collector_b.log_posts[0].headers["x-otel"] == "1", (
        "control: the same headers do reach a destination chosen from OTEL_*"
    )


def test_ocx_headers_are_not_sent_to_an_otel_destination(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    collector_b: OtlpCollector,
) -> None:
    """`OCX_TELEMETRY_HEADERS` is dropped for an OTEL destination, with one warning naming both sources."""
    write_config(ocx, "[telemetry]\nenabled = true\n")
    result = _install(
        ocx,
        published_package,
        {
            "OTEL_EXPORTER_OTLP_ENDPOINT": collector_b.endpoint,
            "OTEL_EXPORTER_OTLP_TIMEOUT": str(DELIVERY_TIMEOUT_MS),
            "OCX_TELEMETRY_HEADERS": "x-ocx=1",
        },
    )
    assert len(collector_b.log_posts) == 1
    assert collector_b.log_posts[0].headers["x-ocx"] is None
    warnings = _warnings(result)
    assert len(warnings) == 1, result.stderr
    assert "OCX_TELEMETRY_HEADERS" in warnings[0]
    assert "[telemetry]" in warnings[0]

    _config_armed(ocx, otlp_collector)
    _install(ocx, published_package, {"OCX_TELEMETRY_HEADERS": "x-ocx=1"})
    assert otlp_collector.log_posts[0].headers["x-ocx"] == "1", (
        "control: the same header reaches a `[telemetry].endpoint` destination"
    )


def test_generic_headers_never_reach_a_logs_endpoint(
    ocx: OcxRunner, published_package: PackageInfo, collector_b: OtlpCollector
) -> None:
    """`OTEL_EXPORTER_OTLP_LOGS_ENDPOINT` takes the logs-specific headers, never the generic ones.

    Ignoring `OTEL_EXPORTER_OTLP_HEADERS` is announced once on stderr, by name, never its value.
    """
    secret = "generic-header-value-not-a-secret"
    env = {
        "OCX_TELEMETRY": "1",
        "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT": collector_b.url(LOGS_PATH),
        "OTEL_EXPORTER_OTLP_HEADERS": f"x-generic={secret}",
        "OTEL_EXPORTER_OTLP_TIMEOUT": str(DELIVERY_TIMEOUT_MS),
    }
    results = [
        _install(ocx, published_package, env),
        _install(
            ocx,
            published_package,
            {**env, "OTEL_EXPORTER_OTLP_LOGS_HEADERS": "x-logs=l1"},
        ),
    ]

    first, second = collector_b.log_posts
    assert first.headers["x-generic"] is None
    assert second.headers["x-generic"] is None
    assert second.headers["x-logs"] == "l1", "control: logs headers are sent"
    for result in results:
        ignored = [w for w in _warnings(result) if "OTEL_EXPORTER_OTLP_HEADERS" in w]
        assert len(ignored) == 1, result.stderr
        assert "OTEL_EXPORTER_OTLP_LOGS_HEADERS" in ignored[0]
        assert secret not in result.stderr


# --- a malformed ambient endpoint ------------------------------------

MALFORMED_ENDPOINTS = [
    pytest.param("not a url", id="not-a-url"),
    pytest.param("ftp://collector.example", id="wrong-scheme"),
    pytest.param("http://user:SECRETPW@127.0.0.1:9", id="userinfo"),
]


@pytest.mark.parametrize("endpoint", MALFORMED_ENDPOINTS)
def test_a_malformed_ambient_endpoint_is_silent_when_unarmed(
    ocx: OcxRunner, published_package: PackageInfo, endpoint: str
) -> None:
    """`OTEL_EXPORTER_OTLP_ENDPOINT` alone never arms, so a bad value costs no warning and no state."""
    _install(ocx, published_package, {})
    baseline = _install(ocx, published_package, {})

    result = _install(ocx, published_package, {"OTEL_EXPORTER_OTLP_ENDPOINT": endpoint})

    assert result.returncode == 0
    assert result.stdout == baseline.stdout
    assert _warnings(result) == [], result.stderr
    assert not _telemetry_state(ocx).exists()


@pytest.mark.parametrize("endpoint", MALFORMED_ENDPOINTS)
def test_a_malformed_ambient_endpoint_warns_by_name_when_armed(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    endpoint: str,
) -> None:
    """an armed run with an unusable `OTEL_EXPORTER_OTLP_ENDPOINT` sends nothing and says so once, never echoing the value."""
    _install(ocx, published_package, {})
    baseline = _install(ocx, published_package, {})

    result = _install(
        ocx,
        published_package,
        {"OCX_TELEMETRY": "1", "OTEL_EXPORTER_OTLP_ENDPOINT": endpoint},
    )

    assert result.returncode == 0
    assert result.stdout == baseline.stdout
    warnings = _warnings(result)
    assert len(warnings) == 1, result.stderr
    assert "OTEL_EXPORTER_OTLP_ENDPOINT" in warnings[0]
    assert "SECRETPW" not in result.stderr and "collector.example" not in result.stderr
    assert not _telemetry_state(ocx).exists()

    _install(ocx, published_package, armed(otlp_collector))
    assert len(otlp_collector.log_posts) == 1, (
        "control: the same run with a usable endpoint sends"
    )


# --- switch versus file ----------------------------------------------


def test_switch_on_beats_enabled_false(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`OCX_TELEMETRY=1` arms a file that says `enabled = false`; without it the file stays off."""
    write_config(
        ocx,
        f'[telemetry]\nenabled = false\nendpoint = "{otlp_collector.endpoint}"\n'
        + DELIVERY_TIMEOUT_LINE,
    )
    _install(ocx, published_package, {})
    assert otlp_collector.requests == []

    _install(ocx, published_package, {"OCX_TELEMETRY": "1"})
    assert len(otlp_collector.log_posts) == 1


# --- managed payload arms --------------------------------------------


def test_managed_payload_arms_and_carries_headers(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """a managed snapshot arms telemetry and its headers reach the wire; `OCX_NO_CONFIG=1` skips the tier."""
    managed_repo = f"{unique_repo}_managed"
    push_managed_config(
        ocx,
        managed_repo,
        "v1",
        f'[telemetry]\nenabled = true\nendpoint = "{otlp_collector.endpoint}"\n'
        + DELIVERY_TIMEOUT_LINE
        + 'headers = { authorization = "Bearer t" }\n',
        tmp_path,
    )
    ref = f"{ocx.registry}/{managed_repo}:v1"
    ocx.run("config", "setup", "--managed-config", ref)
    assert otlp_collector.requests == [], "adopting the tier must not send"

    _install(ocx, published_package, {})
    assert len(otlp_collector.log_posts) == 1
    assert otlp_collector.log_posts[0].headers["authorization"] == "Bearer t"

    _install(ocx, published_package, {"OCX_NO_CONFIG": "1"})
    assert len(otlp_collector.requests) == 1, "the managed tier must be skipped"


def test_managed_payload_with_a_bad_value_leaves_telemetry_off(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    unique_repo: str,
    tmp_path: Path,
) -> None:
    """a managed `[telemetry]` section that parses but holds a bad value is unusable: off, exit 0."""
    managed_repo = f"{unique_repo}_managed_bad"
    push_managed_config(
        ocx,
        managed_repo,
        "v1",
        f'[telemetry]\nenabled = true\nendpoint = "{otlp_collector.endpoint}"\n'
        'timeout = "fast"\n',
        tmp_path,
    )
    ocx.run("config", "setup", "--managed-config", f"{ocx.registry}/{managed_repo}:v1")
    _install(ocx, published_package, {})
    baseline = _install(ocx, published_package, {})

    result = _install(ocx, published_package, {})

    assert result.returncode == 0, result.stderr
    assert result.stdout == baseline.stdout
    assert otlp_collector.requests == []
    assert "fast" not in result.stderr
    warnings = _warnings(result)
    assert len(warnings) == 1 and "timeout" in warnings[0], result.stderr


# --- unusable section ------------------------------------------------


_ENDPOINT_LINE = 'endpoint = "{endpoint}"\n'


@pytest.mark.parametrize(
    ("section", "switch", "key"),
    [
        pytest.param(
            'enabled = true\n{ep}timeout = "fast"\n',
            False,
            "timeout",
            id="enabled-true",
        ),
        pytest.param(
            'enabled = true\n{ep}timeout = "fast"\n',
            True,
            "timeout",
            id="enabled-true-and-switch",
        ),
        pytest.param('{ep}timeout = "fast"\n', True, "timeout", id="switch-only"),
        pytest.param(
            'enabled = "yes"\n{ep}', False, "enabled", id="invalid-enabled-itself"
        ),
    ],
)
def test_unusable_section_turns_telemetry_off_with_one_warning_when_export_was_asked(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    section: str,
    switch: bool,
    key: str,
) -> None:
    """when the run asked for export, an unusable section silences it, names file and key
    (not the value) in one warning, and changes nothing else."""
    _install(ocx, published_package, {})
    baseline = _install(ocx, published_package, {})
    endpoint = _ENDPOINT_LINE.format(endpoint=otlp_collector.endpoint)

    config = write_config(ocx, "[telemetry]\n" + section.format(ep=endpoint))
    env = {"OCX_TELEMETRY": "1"} if switch else {}
    result = _install(ocx, published_package, env)

    assert result.returncode == 0
    assert result.stdout == baseline.stdout
    assert otlp_collector.requests == []
    warnings = _warnings(result)
    assert len(warnings) == 1, result.stderr
    assert str(config) in warnings[0]
    assert key in warnings[0]
    assert "fast" not in result.stderr and "yes" not in result.stderr

    write_config(ocx, f"[telemetry]\nenabled = true\n{endpoint}{DELIVERY_TIMEOUT_LINE}")
    _install(ocx, published_package, env)
    assert len(otlp_collector.log_posts) == 1, (
        "control: the same file without the bad value sends"
    )


def test_unusable_section_is_silent_when_export_was_not_asked(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """broken `headers`, no `OCX_TELEMETRY`, no `enabled`: off, exit 0, no warning, no request."""
    _install(ocx, published_package, {})
    baseline = _install(ocx, published_package, {})
    endpoint = _ENDPOINT_LINE.format(endpoint=otlp_collector.endpoint)
    config = write_config(ocx, f'[telemetry]\n{endpoint}headers = "not-a-table"\n')

    result = _install(ocx, published_package, {})

    assert result.returncode == 0
    assert result.stdout == baseline.stdout
    assert _warnings(result) == [], result.stderr
    assert otlp_collector.requests == []

    # Control: the same broken file does warn once the run asks for export.
    asked = _install(ocx, published_package, {"OCX_TELEMETRY": "1"})
    asked_warnings = _warnings(asked)
    assert len(asked_warnings) == 1, asked.stderr
    assert str(config) in asked_warnings[0] and "headers" in asked_warnings[0]
    assert otlp_collector.requests == []

    # Control: with the value fixed and the switch on, the export arrives.
    write_config(ocx, f"[telemetry]\n{endpoint}{DELIVERY_TIMEOUT_LINE}")
    _install(ocx, published_package, {"OCX_TELEMETRY": "1"})
    assert len(otlp_collector.log_posts) == 1


def test_unusable_section_is_ignored_under_no_config(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """an unlocked user file is not read under `OCX_NO_CONFIG=1`, so its broken section warns nothing."""
    write_config(ocx, '[telemetry]\nenabled = true\ntimeout = "fast"\n')
    env = {**armed(otlp_collector), "OCX_NO_CONFIG": "1"}

    result = _install(ocx, published_package, env)

    assert result.returncode == 0
    assert _warnings(result) == []
    assert len(otlp_collector.log_posts) == 1, "control: the env-armed run sends"


# --- nested ocx ------------------------------------------------------


def _exec_inner(
    ocx: OcxRunner,
    pkg: PackageInfo,
    inner: list[str],
    env: dict[str, str],
    *flags: str,
) -> subprocess.CompletedProcess[str]:
    return ocx.run(
        "package",
        "exec",
        *flags,
        pkg.short,
        "--",
        str(ocx.binary),
        *inner,
        env_overrides=env,
        check=False,
    )


def test_nested_ocx_sends_once_from_the_inner_command(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`ocx package exec` never sends; the `ocx package pull` it launches does, once."""
    ocx.run("package", "install", published_package.short)

    result = _exec_inner(
        ocx,
        published_package,
        ["package", "pull", published_package.short],
        armed(otlp_collector),
    )

    assert result.returncode == 0, result.stderr
    assert len(otlp_collector.requests) == 1
    (export,) = otlp_collector.exports
    (command,) = [r for r in export["records"] if r["event_name"] == COMMAND_EVENT]
    assert command["attributes"]["sh.ocx.command.name"] == "package pull"


def _env_armed_config_destination(
    ocx: OcxRunner, collector: OtlpCollector
) -> dict[str, str]:
    """`OCX_TELEMETRY=1` arms; the `[telemetry].endpoint` destination is the one that honours headers."""
    write_config(
        ocx, f'[telemetry]\nendpoint = "{collector.endpoint}"\n' + DELIVERY_TIMEOUT_LINE
    )
    return {"OCX_TELEMETRY": "1"}


def test_nested_ocx_export_carries_the_callers_telemetry_headers(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`OCX_TELEMETRY_HEADERS` reaches the nested `ocx`, whose one export carries the header."""
    ocx.run("package", "install", published_package.short)
    env = _env_armed_config_destination(ocx, otlp_collector)
    inner = ["package", "pull", published_package.short]

    result = _exec_inner(
        ocx,
        published_package,
        inner,
        {**env, "OCX_TELEMETRY_HEADERS": "x-ocx=secret"},
    )

    assert result.returncode == 0, result.stderr
    (post,) = otlp_collector.log_posts
    assert post.headers["x-ocx"] == "secret"
    (export,) = otlp_collector.exports
    (command,) = [r for r in export["records"] if r["event_name"] == COMMAND_EVENT]
    assert command["attributes"]["sh.ocx.command.name"] == "package pull"


def test_nested_ocx_export_arrives_without_a_header_when_none_is_set(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """With no `OCX_TELEMETRY_HEADERS` the nested export still arrives, carrying no custom header."""
    ocx.run("package", "install", published_package.short)
    env = _env_armed_config_destination(ocx, otlp_collector)

    result = _exec_inner(
        ocx, published_package, ["package", "pull", published_package.short], env
    )

    assert result.returncode == 0, result.stderr
    (post,) = otlp_collector.log_posts
    assert post.headers["x-ocx"] is None


def test_a_child_ocx_under_an_offline_parent_does_not_arm(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """offline reaches the child through the received narrowing, so the child sends nothing."""
    ocx.run("package", "install", published_package.short)
    inner = ["package", "pull", published_package.short]

    control = _exec_inner(ocx, published_package, inner, armed(otlp_collector))
    assert control.returncode == 0, control.stderr
    assert len(otlp_collector.log_posts) == 1, "control: the online child must send"

    result = ocx.run(
        "--offline",
        "package",
        "exec",
        published_package.short,
        "--",
        str(ocx.binary),
        *inner,
        env_overrides=armed(otlp_collector),
        check=False,
    )
    assert result.returncode == 0, result.stderr
    assert len(otlp_collector.requests) == 1, "the offline child sent a request"


def test_nested_ocx_under_toolchain_exec_sends_once_and_shares_the_execution_record_pids(
    ocx: OcxRunner,
    published_package: PackageInfo,
    otlp_collector: OtlpCollector,
    tmp_path: Path,
) -> None:
    """`ocx exec -- ocx package pull` sends once, from the inner command; on POSIX the exec
    keeps the pid, so the execution record and the export agree on pid and parent pid."""
    pkg = published_package
    project = tmp_path / "proj"
    project.mkdir()
    (project / "ocx.toml").write_text(
        f'[tools]\n{pkg.repo} = "{ocx.registry}/{pkg.repo}:{pkg.tag}"\n',
        encoding="utf-8",
    )
    ocx.run("--project", str(project), "lock")
    ocx.run("--project", str(project), "pull")
    sink = tmp_path / "records"
    sink.mkdir()

    proc = subprocess.Popen(
        [
            str(ocx.binary),
            "--project",
            str(project),
            "exec",
            "--records-dir",
            str(sink),
            "--",
            str(ocx.binary),
            "package",
            "pull",
            pkg.short,
        ],
        env={**ocx.env, **armed(otlp_collector)},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    _, stderr = proc.communicate(timeout=120)
    assert proc.returncode == 0, stderr

    assert len(otlp_collector.requests) == 1, "the outer `ocx exec` must not send"
    (export,) = otlp_collector.exports
    (command,) = [r for r in export["records"] if r["event_name"] == COMMAND_EVENT]
    assert command["attributes"]["sh.ocx.command.name"] == "package pull"

    if sys.platform == "win32":
        return  # ocx spawns rather than execs there: the pids legitimately differ
    # Final records are `{time}-{pid}-{rand}.json`; an in-flight temp is `.tmp*` with no `.json`.
    (record_path,) = sorted(sink.glob("*.json"))
    process = json.loads(record_path.read_text(encoding="utf-8"))["process"]
    assert process["pid"] == proc.pid, "control: the record names the exec'd process"
    assert export["resource"]["process.pid"] == process["pid"]
    assert process["parent"]["pid"] == os.getpid()
    assert export["resource"]["process.parent_pid"] == process["parent"]["pid"]


def test_clean_exec_drops_env_arming_but_not_config_arming(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`--clean` removes `OCX_TELEMETRY` from the child; a config file the home still names keeps arming."""
    ocx.run("package", "install", published_package.short)
    inner = ["clean", "--dry-run"]

    env_only = _exec_inner(
        ocx, published_package, inner, armed(otlp_collector), "--clean"
    )
    assert env_only.returncode == 0, env_only.stderr
    assert otlp_collector.requests == []

    _config_armed(ocx, otlp_collector)
    config_armed = _exec_inner(ocx, published_package, inner, {}, "--clean")
    assert config_armed.returncode == 0, config_armed.stderr
    assert len(otlp_collector.log_posts) == 1, (
        "control: the inner command ran and reached the collector"
    )


# --- CI --------------------------------------------------------------


def test_export_runs_in_ci(
    ocx: OcxRunner, published_package: PackageInfo, otlp_collector: OtlpCollector
) -> None:
    """`CI=true` and a piped stderr never stop the export."""
    env = {**armed(otlp_collector), "CI": "true", "GITHUB_ACTIONS": "true"}

    _install(ocx, published_package, env)

    assert len(otlp_collector.log_posts) == 1
