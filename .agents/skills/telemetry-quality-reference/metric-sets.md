---
title: Metric Sets per Use Case
summary: The nine metric tables (CLI, CI pipeline, build tool, batch job, long-running service, library, desktop app, AI agent, test run) with question, name, instrument, unit, dimensions with value counts, temporality, buckets, derived ratio, source signal and new-or-derived, plus the index from use case to shipped dashboard
---

# Metric Sets per Use Case

Owns the shipped decision of which metrics each kind of process defines, so a metric is chosen from a written row and never from habit. The rules that bind these rows are TEL-MET-01 to TEL-MET-10 (`metrics.md`), TEL-SIG-02 to TEL-SIG-04 (`signals.md`) and TEL-ATTR-04 and TEL-ATTR-08 (`vocabulary.md`). The DSK, LIB and TST tables were exercised only through the `desktop`, `library` and `tests` boards against synthetic data: no real app, host application or test run has emitted them (UNVERIFIED, 2026-12-04). A new metric starts by copying the nearest row here, and a row that does not exist yet is written before the instrument (TEL-MET-01).

Contents: [Dates and Versions](#dates-and-versions) · [Index](#index-use-case-to-table-to-dashboard) ·
[Definitions](#definitions) · [CLI](#cli) · [CI Pipeline](#ci-pipeline) · [Build Tool](#build-tool) ·
[Batch Job](#batch-job) · [Long-Running Service](#long-running-service) · [Library](#library) ·
[Desktop App and Editor Extension](#desktop-app-and-editor-extension) · [AI Agent](#ai-agent) · [Test Run](#test-run) ·
[What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. The tables are program decisions assembled from the sources below. Re-check the semconv rows at the next semantic-conventions release, or after 6 months.

| Fact | Value (as of 2026-12) | Source and source date |
|---|---|---|
| Stable names reused as written | `http.server.request.duration`, `http.client.request.duration` (Stable, `s`); `process.*` metrics are mostly Release Candidate under a Development banner | [HTTP metrics](https://opentelemetry.io/docs/specs/semconv/http/http-metrics/), [process metrics](https://opentelemetry.io/docs/specs/semconv/system/process-metrics/), read 2026-12-04 |
| CI/CD metrics | Release Candidate: `cicd.pipeline.run.duration`, `.active`, `.errors`, `cicd.worker.count`, `cicd.system.errors`. No queue, retry or attempt metric | [CI/CD metrics](https://opentelemetry.io/docs/specs/semconv/cicd/cicd-metrics/), read 2026-12-04 |
| GenAI metric names | release v0.1.0, every metric `development`, names as in AGT-2 to AGT-7 | [semantic-conventions-genai](https://github.com/open-telemetry/semantic-conventions-genai/releases/tag/v0.1.0), 2026-11-21 |
| DORA | five metrics (rework rate added; time to restore became failed deployment recovery time) | [dora.dev](https://dora.dev/guides/dora-metrics/), page updated 2026-01-05 |
| Test attributes | `test.suite.name`, `test.case.result.status` and the rest of the test registry are Development | [test registry](https://opentelemetry.io/docs/specs/semconv/registry/attributes/test/), read 2026-12-04 |
| Build Event Protocol fields behind BLD-1 to BLD-4 | `wall_time_in_ms`, `critical_path_time`, `ActionCacheStatistics`, `actions_executed`. The mapping from other build tools is unverified (UNVERIFIED, 2026-12-04) | Bazel `build_event_stream.proto`, read 2026-12-04 |
| Bucket sets, series budgets, the 16-command cap | **pinned** program choices, not spec values. An adopter overrides once, with a reason beside the row | none |

## Index: Use Case to Table to Dashboard

A use case with no shipped dashboard says why. Dashboards live in `telemetry-dashboards-reference` (`dashboards/<name>.json`, rendered from the committed spec).

| Use case | Metric table | Dashboard |
|---|---|---|
| CLI | CLI-1 to CLI-8 | `cli-usage` |
| CI pipeline | CI-1 to CI-9 | `ci-pipeline` |
| Build tool | BLD-1 to BLD-7 | `build` |
| Batch job | BAT-1 to BAT-6 | `batch` |
| Long-running service | SVC-1 to SVC-8 | `service-red` |
| AI agent | AGT-1 to AGT-9 | `agent` |
| Library | LIB-1 to LIB-3 | `library` (a board to copy into the host's own dashboard; the host owns the final view and its variables) |
| Desktop app and editor extension | DSK-1 to DSK-5 | `desktop` (startup p95, crash-free sessions, jank, feature use, operation latency; every ratio is the opted-in cohort) |
| Test run | TST-1 to TST-3 | `tests` (suite duration, first-attempt pass ratio, flaky share by suite); per-case flake and TST-4 stay a query over spans, recipe Q05 and Q07 (`telemetry-dashboards-reference/queries.md`) |

## Definitions

`<ns>` is the reverse-domain prefix the project owns (TEL-ATTR-04). `error.type` is absent on success and comes from a closed set with `_OTHER` (TEL-ATTR-08). Counted values include "absent". Version comes from the promoted `service.version` resource attribute, never from a metric dimension. There is no `os` or caller split on any metric: both come from records (TEL-SIG-04). Attempt is never a metric dimension (TEL-CI-09, TEL-SIG-03).

- `B_fast`, `B_long`, `B_queue`, `exp3`: the bucket sets of TEL-MET-04 (`metrics.md` lists the boundaries). `HTTP+T` = the HTTP advised set (0.005 to 10 s) plus the SLO threshold as a boundary.
- **Temporality**: `derived` = computed in the Collector from records or spans (`count`, `spanmetrics`, `signal_to_metrics`; TEL-SIG-02) and sent to Prometheus cumulative through `delta_to_cumulative` (TEL-MET-03). `cum` = in-process cumulative. `delta` = in-process delta. `last` = a pushed gauge, last value.
- **Source** = the signal that supplies the number. **New/derived** = `derived` when the metric is computable from records or spans already emitted, `new` when it needs a new instrument or field (TEL-MET-01).
- Series budget per instrument is at most 100 by design (TEL-SIG-04). The product of the dimension value counts is stated per row.

## CLI

One record per invocation, no in-process meter (TEL-SIG-02). Per version, CLI-1 is 16 commands times 6 error values = 96 series, multiplied by at most 3 live versions through the promoted `service.version`. Startup time (CLI-2) and peak memory (CLI-7) are record fields turned into histograms in the Collector, never instruments.

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| CLI-1 | How long do commands take, and which fail how? | `<ns>.command.duration` | Histogram | `s` | `<ns>.command.name` (at most 16 incl. `_OTHER`), `error.type` (at most 6) | derived | `B_fast` | error ratio = count{`error.type` present} / count; slow share = 1 - bucket{le=1} / count | command record | derived |
| CLI-2 | Does startup (and telemetry) cost user-visible time? | `<ns>.process.startup.duration` | Histogram | `s` | none | derived | `B_fast` | over-budget share = 1 - bucket{le=budget} / count | record field | new field |
| CLI-3 | Which remote calls are slow or failing? | `http.client.request.duration` (only with an SDK trace pipeline, from client spans) | Histogram | `s` | `http.request.method` (at most 4), `server.address` (configured registries at most 4 + `_OTHER`), `error.type` (at most 5) | derived (`spanmetrics`) | `B_fast` | failed-call ratio = count{`error.type`} / count | client spans | derived |
| CLI-4 | Do caches work? | `<ns>.cache.lookups` | Counter | `{lookup}` | `<ns>.cache.name` (at most 4), `<ns>.cache.result` (2: `hit`, `miss`) | derived (`count`) | n/a | hit ratio = hit / (hit + miss) of that cache | cache records | derived |
| CLI-5 | How much data moves per command? | `<ns>.transfer.size` | Histogram | `By` | `<ns>.command.name` (at most 16) | derived | `exp3`, or 1 KiB to 1 GiB in powers of 4 | none | record field | new field |
| CLI-6 | Where inside a command does time go? | `<ns>.stage.duration` | Histogram | `s` | `<ns>.stage` (at most 4: `resolve`, `download`, `extract`, `_OTHER`) | derived | `B_fast` | stage share = sum{stage} / sum(CLI-1) | stage spans or fields | derived |
| CLI-7 | Does it fit runner memory? | `<ns>.process.memory.peak` | Histogram | `By` | `<ns>.command.name` (at most 16) | derived | `exp3` | none | record field | new field |
| CLI-8 | Which versions, OSes and callers (human, CI, agent) are active? | no instrument: `service.version` promoted label; OS and caller answered from records | n/a | n/a | `service.version` (at most 3 live) | n/a | n/a | version share = commands{version} / commands (opted-in cohort, TEL-MET-10); CI share = CI commands / commands | command record | derived |

## CI Pipeline

Run id, attempt number and trace id stay on spans and records (TEL-CI-09). First-attempt failure rate comes from records or spans keyed by (run id, attempt), never from CI-1. Delivery completeness (expected against received records) is TEL-RUN-09's check, not a metric.

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| CI-1 | How long do pipelines take and how do they end? | `cicd.pipeline.run.duration` (RC) | Histogram | `s` | `cicd.pipeline.name` (at most 8), `cicd.pipeline.result` (6) = 48; no attempt dimension | cum (server-side exporter) or derived (per-run exporter) | `B_long` | success ratio = result=success / finished runs | run spans | derived |
| CI-2 | How long do jobs wait for a runner? | `<ns>.ci.job.queue.duration` | Histogram | `s` | `cicd.pipeline.name` (at most 8), `<ns>.ci.runner.class` (at most 4) | as CI-1 | `B_queue` | long-wait share = 1 - bucket{le=60} / count | job rows from the provider | new |
| CI-3 | How long does each job take? | `<ns>.ci.job.duration` | Histogram | `s` | `cicd.pipeline.name` (at most 8), `<ns>.ci.job.name` (job family, matrix suffix stripped, at most 6), result (2: success, failure) = 96 | as CI-1 | `B_long` | none; report success-only and all separately (p95 439.8 against 508.5 s on 431 runs) | job spans | derived |
| CI-4 | How often are runs rerun? | `<ns>.ci.pipeline.run.retries` | Counter | `{retry}` | `cicd.pipeline.name` (at most 8), `<ns>.ci.retry.cause` (3) | as CI-1 | n/a | `rerun_rate_runs` = runs with attempt > 1 / runs (10.21 percent measured); `retry_load_attempts` = retry attempts / first attempts (14.8 percent) | run records | derived |
| CI-5 | How often does a rerun cure a failure? | no instrument; a query keyed by run id | derived | `1` | n/a | n/a | n/a | `flake_cured_runs_share` = runs {attempt-1 failure, final success} / runs (6.5 percent measured); `first_failure_cure_share` = cured / reruns after a failure (65 percent); a lower bound | run spans keyed by (run id, attempt) | derived |
| CI-6 | Are runners saturated? | `cicd.pipeline.run.active` `{run}`; `cicd.worker.count` `{worker}` (RC) | UpDownCounter | `{run}`, `{worker}` | `cicd.pipeline.run.state` (3) x pipeline (at most 8); `cicd.worker.state` (3) | cum | n/a | busy share = workers{busy} / workers | CI system | new |
| CI-7 | What breaks in the CI system itself? | `cicd.pipeline.run.errors`, `cicd.system.errors` (RC) | Counter | `{error}` | pipeline (at most 8) x `error.type` (at most 5); `cicd.system.component` (3) | cum | n/a | none | CI system | new |
| CI-8 | Delivery performance (DORA five) | `<ns>.deploy.lead_time`, `<ns>.deploy.recovery.duration`; deploy count from the count of `<ns>.deploy.duration` | Histogram | `s` | `<ns>.deploy.environment` (at most 3), `<ns>.deploy.outcome` (at most 3) | cum or derived | `B_long` | change fail rate = failed deploys / deploys; rework rate = unplanned deploys / deploys | deploy records | new |
| CI-9 | Has a scheduled pipeline run recently? | `<ns>.job.last_success.timestamp` (shared with BAT-1) | Gauge | `s` (Unix) | `<ns>.job.name` (at most 20) | last | n/a | age = time() - last_over_time(ts[7d]) | job exit hook | new |

## Build Tool

Bazel fields come from the Build Event Protocol (see Dates and Versions); the mapping for other tools is unverified. `BLD-3` has three result values and 72 series.

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| BLD-1 | How long does a build take, cold or warm? | `<ns>.build.duration` | Histogram | `s` | `<ns>.build.tool` (at most 6), `<ns>.build.command` (2), result (3), `<ns>.build.warmth` (2) = 72 | derived | `B_long` | warm/cold p90 ratio; failure share = result=failure / builds | build trace or record | derived |
| BLD-2 | What bounds the build? | `<ns>.build.critical_path.duration` | Histogram | `s` | tool (at most 6) | derived | `B_long` | parallel slack = critical path / wall time | build event stream | derived |
| BLD-3 | Which cache hits? | `<ns>.build.cache.requests` | Counter | `{request}` | `<ns>.build.cache.kind` (4), result (3: `hit`, `miss`, `uncacheable`), tool (at most 6) = 72 | derived | n/a | hit ratio per kind = hit / (hit + miss) of that kind, `uncacheable` reported apart; never build-wide from the deprecated `remote_cache_hits` (BZL-CI-32) | executor records | derived |
| BLD-4 | How much work was done? | `<ns>.build.actions` | Counter | `{action}` | `<ns>.build.action.state` (2), tool (at most 6) | derived | n/a | executed share = executed / created | build event stream | derived |
| BLD-5 | What parallelism was achieved? | `<ns>.build.parallelism` | Histogram | `1` | tool (at most 6) | derived | 1, 2, 4, 8, 16, 32, 64 | cpu time / wall time, computed at export | build event stream | derived |
| BLD-6 | How much memory does the build host need? | `<ns>.build.memory.peak` | Histogram | `By` | tool (at most 6) | derived | `exp3` | none | build event stream | new field |
| BLD-7 | What does remote caching cost on the network? | `<ns>.build.network.io` | Counter | `By` | `network.io.direction` (2) | derived | n/a | none | build event stream | derived |

## Batch Job

A batch job keeps an in-process meter (on the TEL-SIG-02 list), delta temporality, exported in the exit flush (TEL-RUN-08).

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| BAT-1 | When did it last succeed? | `<ns>.job.last_success.timestamp` | Gauge | `s` (Unix) | `<ns>.job.name` (at most 20) | last | n/a | age = time() - last_over_time(ts[7d]) | job exit hook | new |
| BAT-2 | How long did the run and each stage take? | `<ns>.job.duration`, `<ns>.job.stage.duration` | Histogram | `s` | job (at most 20) x result (2); job x `<ns>.job.stage` (at most 5) | delta | `B_long` | none | job meter | new |
| BAT-3 | Did it cover enough input? | `<ns>.job.items` | Counter | `{item}` | job (at most 20), `<ns>.item.result` (3) | delta | n/a | coverage = processed / (processed + failed + skipped) | job meter | new |
| BAT-4 | How fresh is the output? | `<ns>.job.output.timestamp` | Gauge | `s` (Unix) | job (at most 20) | last | n/a | freshness = time() - ts | job meter | new |
| BAT-5 | Were outputs valid? | `<ns>.job.validation.failures` | Counter | `{record}` | job (at most 20), `<ns>.validation.rule` (at most 5) | delta | n/a | correctness = 1 - failures / processed | job meter | new |
| BAT-6 | Did it retry itself into trouble? | `<ns>.job.attempts` | Counter | `{attempt}` | job (at most 20), result (2) | delta | n/a | attempts per run = attempts / runs | job meter | new |

## Long-Running Service

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| SVC-1 | Rate, errors and latency per route | `http.server.request.duration` (Stable) | Histogram | `s` | `http.request.method` (at most 5), `http.route` (at most 10, grouped), (`http.response.status_code`, `error.type`) jointly at most 12; `url.scheme` dropped by a View = 600, a documented TEL-SIG-04 waiver (SHOULD) below the SDK's 2000 backstop | cum | `HTTP+T` | 5xx ratio = 5xx / requests; latency SLI = bucket{le=0.5} / count | SDK meter | new |
| SVC-2 | How many requests are in flight? | `http.server.active_requests` (Development, opt-in) | UpDownCounter | `{request}` | method (at most 5), scheme (at most 2) | cum | n/a | none | SDK meter | new |
| SVC-3 | Is the CPU saturated? | `process.cpu.time` (RC) | Counter | `s` | `cpu.mode` (3) | cum | n/a | utilisation = rate / cores | runtime metrics | new |
| SVC-4 | Is memory under pressure? | `process.memory.usage` (RC) | UpDownCounter | `By` | none | cum | n/a | none | runtime metrics | new |
| SVC-5 | Are descriptors or threads running out? | `process.unix.file_descriptor.count`, `process.thread.count` (RC) | UpDownCounter | `{file_descriptor}`, `{thread}` | none | cum | n/a | fd use = count / limit | runtime metrics | new |
| SVC-6 | Is work waiting? | `<ns>.queue.depth`, `<ns>.queue.wait.duration` | UpDownCounter; Histogram | `{item}`; `s` | `<ns>.queue.name` (at most 5) | cum | `B_queue` | none | SDK meter | new |
| SVC-7 | Is a dependency the cause? | `http.client.request.duration` (Stable) | Histogram | `s` | `server.address` (closed, at most 5), status code (at most 8), `error.type` (at most 5) | cum | `HTTP+T` | dependency error ratio | SDK meter | new |
| SVC-8 | Does it meet the SLO? | `slo:*` series generated by Sloth from SVC-1 | recording rules | `1` | `sloth_slo` | n/a | n/a | burn rate = error ratio / (1 - objective) | SVC-1 | derived |

## Library

A library inherits the host's temporality and pipeline and emits only when the host opts in (`CS-OBS-15`, `CS-OBS-22`, `PY-OBS-01`, `GO-OBS-02`). `<lib>` is the library's own reverse-domain name.

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| LIB-1 | How long do my public operations take, and how do they fail? | `<lib>.client.operation.duration` | Histogram | `s` (a shipped `ms` keeps its unit, `CS-OBS-22`) | `<lib>.operation` (at most 10), `error.type` (at most 6) = 60 | the host's | `B_fast` | failure ratio = count{`error.type`} / count | API meter | new |
| LIB-2 | Do retries hide trouble? | `<lib>.client.operation.retries` | Counter | `{retry}` | `<lib>.operation` (at most 10) | the host's | n/a | retry share = retries / LIB-1 count | API meter | new |
| LIB-3 | Is the HTTP work healthy? | reuse `http.client.request.duration` from the host's instrumentation; never duplicate it | n/a | n/a | n/a | n/a | n/a | n/a | host | derived |

## Desktop App and Editor Extension

Usage-telemetry rules apply (TEL-USE, TEL-PRIV). The installation id is never a dimension. An interactive desktop app keeps no offline spool (TEL-RUN-13).

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| DSK-1 | How fast does it start or activate? | `<ns>.app.startup.duration` | Histogram | `s` | `<ns>.app.start.type` (2: `cold`, `warm`) | delta | `B_fast` | none | main-process meter | new |
| DSK-2 | Are sessions crash-free? | `<ns>.app.sessions` | Counter | `{session}` | `<ns>.app.session.outcome` (3: `clean`, `crashed`, `force_quit`) | delta | n/a | crash-free = 1 - sessions{`crashed`} / sessions (opted-in cohort) | main-process meter | new |
| DSK-3 | Is the UI smooth? | `<ns>.app.frames` | Counter | `{frame}` | `<ns>.app.screen` (at most 10), `<ns>.app.frame.class` (2: `smooth`, `jank`) = 20 | delta | n/a | jank share = frames{`jank`} / frames | main-process meter | new |
| DSK-4 | Which features are used? | `<ns>.app.feature.uses` | Counter | `{use}` | `<ns>.app.feature` (at most 30, reviewed per release) | delta | n/a | feature share = uses{f} / sum of uses (opted-in cohort) | main-process meter | new |
| DSK-5 | How long do user operations take? | `<ns>.app.operation.duration` | Histogram | `s` | `<ns>.app.operation` (at most 10), `error.type` (at most 6) | delta | `B_fast` | failure ratio = count{`error.type`} / count | main-process meter | new |

## AI Agent

All `gen_ai.*` names are GenAI v0.1.0 (Development); the pin is TEL-AGENT-01 and TEL-MET-09 governs the names. A task-scoped agent run keeps no meter: its metrics derive in the Collector from agent spans (TEL-SIG-02). Only an agent server keeps an in-process meter.

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| AGT-1 | Which agents drive my CLI? | no metric: the caller tag on the CLI record (TEL-USE-10; a multi-agent match collapses to `multiple`) | n/a | n/a | closed set (at most 7) | n/a | n/a | agent share = agent commands / commands | command record | derived |
| AGT-2 | How long does an agent invocation take? | `gen_ai.invoke_agent.duration` (in-process) or `gen_ai.client.invoke_agent.duration` (remote) | Histogram | `s` | `gen_ai.operation.name` (2), `gen_ai.agent.name` (at most 10), `error.type` (at most 5) = 100 | derived for a task-scoped run, cum for a server | `B_long` | error ratio = count{`error.type`} / count | agent spans or SDK | new |
| AGT-3 | How much model and tool work per invocation? | `gen_ai.invoke_agent.inference_calls`, `.tool_calls` | Histogram | `{inference_call}`, `{tool_call}` | `gen_ai.agent.name` (at most 10) | as AGT-2 | 1, 2, 5, 10, 20, 50, 100, 200 (program choice) | none | agent SDK | new |
| AGT-4 | Which tool is slow or failing? | `gen_ai.execute_tool.duration` | Histogram | `s` | `gen_ai.tool.name` (at most 20, only if bounded), `error.type` (at most 5) = 100 | as AGT-2 | `B_fast` | tool error ratio = count{`error.type`} / count | tool spans | derived |
| AGT-5 | How slow is the model? | `gen_ai.client.inference.duration`, `.time_to_first_chunk` | Histogram | `s` | `gen_ai.operation.name` (at most 2), `gen_ai.provider.name` (at most 2), `gen_ai.request.model` (at most 5), `error.type` (at most 5) = 100 | as AGT-2 | `B_fast` | none | model-call spans | derived |
| AGT-6 | How many tokens (the cost driver)? | `gen_ai.client.inference.usage.input_tokens`, `.output_tokens`, `.cache_read.input_tokens`, `.cache_write.input_tokens`, `.reasoning.output_tokens` | Counter | `{token}` | `gen_ai.token.modality` (at most 3), provider (at most 2), model (at most 5) = 30 | as AGT-2 | n/a | tokens per run = (input + output) / AGT-2 count; never add cache_read to input (the subset relation is UNVERIFIED, 2026-12-04) | model-call spans | derived |
| AGT-7 | Token spread per call | `gen_ai.client.inference.operation.input_tokens`, `.output_tokens` | Histogram | `{token}` | as AGT-6 | as AGT-2 | `exp3` | none (never a cost source) | model-call spans | derived |
| AGT-8 | Turn latency, prompt to answer | `<ns>.agent.turn.duration` | Histogram | `s` | `gen_ai.agent.name` (at most 10), `<ns>.agent.turn.outcome` (at most 4) | as AGT-2 | `B_long` | none | turn spans | derived |
| AGT-9 | Did the task succeed? | `<ns>.agent.task.outcome` | Counter | `{task}` | agent (at most 10), `<ns>.task.result` (4) | as AGT-2 | n/a | task success ratio = success / tasks; cost per task = sum of AGT-6 x a dated price / tasks (query time only; recipe Q13 in telemetry-dashboards-reference) | task records | new |

## Test Run

Per TEL-SIG-02 a test run keeps no in-process meter: metrics are derived from per-attempt test spans with the report's real timestamps (TEL-SIG-09, TEL-TIME-02). Case names are unbounded and stay on spans.

| ID | Question | Metric | Instrument | Unit | Dimensions (value count) | Temporality | Buckets | Derived ratio = numerator / denominator | Source | New/derived |
|---|---|---|---|---|---|---|---|---|---|---|
| TST-1 | How long does each suite take? | `<ns>.test.suite.duration` | Histogram | `s` | `test.suite.name` (at most 10), `test.suite.run.status` (at most 5: `passed`, `failed`, and others the runner reports) | derived (`spanmetrics`) | `B_long` | none | suite spans | derived |
| TST-2 | How many cases pass or fail? | `<ns>.test.case.count` | Counter | `{test_case}` | `test.suite.name` (at most 10), `test.case.result.status` (2), `<ns>.test.retry` (2: `first`, `retry`) = 40 | derived (`count`) | n/a | pass ratio = cases{`first`, `pass`} / cases{`first`}; flaky share by suite = cases{`retry`, `pass`} / cases{`first`}, a lower bound: a failed case that is never retried is not counted | attempt spans | derived |
| TST-3 | Which tests flake? | no metric: a query keyed by (suite, case, commit) across attempts and reruns | n/a | n/a | n/a | n/a | n/a | flaky share = cases with both pass and fail / executed cases | attempt spans | derived |
| TST-4 | Did every result reach the backend? | no metric: the TEL-RUN-09 expected count from the test report | n/a | n/a | n/a | n/a | n/a | landed spans / report cases | report and spans | derived |

## What Agents Get Wrong Here

1. **Applying RED to a CLI.** A request-rate panel for a process that lives 300 ms. The CLI table is a per-invocation record with derived histograms (CLI-1, TEL-MET-01).
2. **An attempt, run id or caller label on a metric.** It looks useful for debugging and multiplies series without bound. Use the record store (TEL-SIG-03, TEL-CI-09, TEL-MET-08).
3. **Delta from a process that is not allowed a meter.** CLIs, CI steps and test runs derive in the Collector (TEL-SIG-02); only batch jobs, services, the desktop main process and agent servers keep a meter (TEL-SIG-02, TEL-MET-03).
4. **HTTP buckets on a CI duration, or a boundary missing from an SLO threshold** (TEL-MET-04, TEL-MET-05).
5. **Build-wide cache ratio from one counter**, or a cache result with two values when the executor reports `uncacheable` (BLD-3).
6. **Inventing GenAI cost and turn metric names.** Cost and turn latency are query-time derivations (AGT-8, AGT-9, TEL-MET-09).
