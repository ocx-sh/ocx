---
title: Telemetry Clocks and Timestamps
summary: The TEL-TIME rows for monotonic durations, converters that take times from the source record, one clock for intervals across machines, and no local time in usage data
---

# Telemetry Clocks and Timestamps

Owns where a duration or a timestamp comes from: the monotonic clock for durations, source times for converters, one clock for an interval that crosses machines, and UTC-only usage data. Real span start and end are TEL-SIG-09 (`signals.md`). Nanosecond encoding of a timestamp belongs to the language rows (TEL-PY-09, TEL-SH-04). Which usage fields may be collected at all is TEL-PRIV (`privacy.md`).

Contents: [Dates and Versions](#dates-and-versions) · [Running the Checks](#running-the-checks) ·
[Rows](#rows) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. Re-check a row on the event in its last column.

| Fact | Value and source | Rows | Re-check |
|---|---|---|---|
| Go monotonic reading | `Round(0)`, `UTC()` and `In()` strip it ([time package](https://pkg.go.dev/time#hdr-Monotonic_Clocks)) | 01 | each Go release |
| Python `perf_counter()` | the same clock as `monotonic()` on CPython 3.13 and later ([time docs](https://docs.python.org/3/library/time.html), 3.13 and 3.14 docs) | 01 | each CPython release |
| Explicit span start and end | an explicit start "SHOULD only be set when span creation time has already passed"; an omitted end becomes the current time ([trace API](https://opentelemetry.io/docs/specs/otel/trace/api/)) | 02 | 12 months |
| Log record clocks | `Timestamp` is the origin clock, `ObservedTimestamp` the collector's ([logs data model](https://opentelemetry.io/docs/specs/otel/logs/data-model/)) | 02 | 12 months |
| Clock skew | neither the logs nor the metrics data model defines skew correction | 03 | 12 months |
| CI job timestamps | `created_at`, `started_at` and `completed_at` are server-assigned ([jobs API](https://docs.github.com/en/rest/actions/workflow-jobs?apiVersion=2022-11-28)) | 03 | 12 months |
| Weekly upload decoupled from event time | upload timing is separate from event time ([Go telemetry](https://go.dev/doc/telemetry)) | 04 | 12 months |

## Running the Checks

`CHECKS` is this skill's `checks` directory. A check passes when it prints nothing; gate on the output, never the exit code. Run `sh "$CHECKS"/telemetry-lint.sh --self-test` first. `TEL-TIME-02` has only a locator, `v_time_02`, outside the default run: each hit is read, not failed. Variables are in the header of [checks/telemetry-lint.sh](checks/telemetry-lint.sh).

## Rows

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-TIME-01 | Time exported durations with the monotonic API, not a wall-clock difference. Rust: `Instant` (trap: `SystemTime` subtraction). Python: `time.perf_counter()` or `time.monotonic()` (trap: `time.time()` "can go backwards"). Go: `time.Since` on an unstripped `time.Now()` (trap: `Round(0)`, `UTC()`, `In()` strip the monotonic reading). .NET: `Stopwatch`. JS: `performance.now()` (trap: `Date.now()`). Shell has none; TEL-SH-04 governs its timestamps. | Generic practice, so SHOULD. What this set adds is the trap list and the lint scope. | `sh "$CHECKS"/telemetry-lint.sh v_time_01`, scoped to telemetry paths on purpose: an unscoped run hits every wall-clock age and timeout check in hooks and tests. A one-line grep sees only a subtraction on the same line; `end = time.time(); d = end - start` passes it. The real gate is a unit test per converter or producer that asserts a positive duration across a mocked wall-clock step. `duration_since(UNIX_EPOCH)`, `Instant::elapsed` and `performance.now()` are not hits. | SHOULD |
| TEL-TIME-02 | A converter that builds spans or log records after the fact (JUnit, build events, CI API, log file) takes every start, end and event time from the source record and passes start and end explicitly. Normalise a source time that is local to UTC with the zone explicit (a JUnit timestamp without an offset is local time) before it becomes epoch nanoseconds. On a log record set `Timestamp` from the source and `ObservedTimestamp` to the conversion time. A producer recording its own event sets both from one clock read. | An explicit start is for a span whose creation time has passed, and an omitted end becomes the current time, so a converter that passes only the start ends every span at conversion time ([trace API](https://opentelemetry.io/docs/specs/otel/trace/api/)). `Timestamp` is the origin clock and `ObservedTimestamp` the collector's ([logs data model](https://opentelemetry.io/docs/specs/otel/logs/data-model/)). A local time read as UTC shifts a whole run by the zone offset. | `sh "$CHECKS"/telemetry-lint.sh v_time_02` (locator): prints a telemetry or OTLP source file that sets a span start time (a bare `start_time` or `startTimeUnixNano`, not `completion_start_time` or `start_time_unix_nano`; paths containing `metric` are skipped) and never an end time. An ingest receiver or an OTLP metric converter is not a TEL-TIME-02 converter: a metric datapoint has a start time and no end by design. Test-only, the real gate: a golden test converts a fixture with known times, including one with a local-time stamp, and asserts that each span's start and end, and each record's `Timestamp`, equal the fixture's in UTC. | MUST |
| TEL-TIME-03 | Compute an interval that crosses machines (queue time, hop latency) from one clock. Take both ends from one provider record (job `created_at`, `started_at`, `completed_at`) or both from one host's monotonic clock. Never subtract timestamps taken on two runners. Never shift a span's timestamps to "fix" a child that starts before its parent. | Neither the logs nor the metrics data model defines skew correction. The job timestamps are server-assigned. Queue time as `started_at` minus `created_at` is an inference from those fields. | Review: each derived interval metric names a single timestamp source. | SHOULD |
| TEL-TIME-04 | Never put local time, a UTC offset or a time-zone name into a usage attribute. Time travels only in OTLP's epoch-nanosecond fields, which are UTC by construction. If coarse time is wanted, coarsen at the first storage hop, never in the client. | An offset or zone narrows a user's location: the same device-fingerprint class TEL-PRIV-09 bans, though not on its list. Client-side bucketing protects nothing against the receiver: a per-invocation export arrives at the moment it is sent, and Go's weekly upload works only because upload is decoupled from event time ([Go telemetry](https://go.dev/doc/telemetry)). | `sh "$CHECKS"/telemetry-lint.sh v_time_04` over telemetry paths (tests excluded): `Local::now`, `chrono::Local`, `datetime.now()`, `DateTime.Now`, `toLocale...String`, `time.Local`. | SHOULD |

## What Agents Get Wrong Here

- The shortest code reads the wall clock: `time.time() - t0`, a `SystemTime` subtraction, `Date.now()` for a latency: TEL-TIME-01.
- A converter that sets only the start, so every span ends "now", or reads a local-time stamp as UTC: TEL-TIME-02, TEL-SIG-09.
- Queue time from two runners' clocks, or shifting timestamps to hide skew: TEL-TIME-03.
- `datetime.now()` local time or a zone name in a usage event: TEL-TIME-04.
