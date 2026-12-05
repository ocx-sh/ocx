---
title: Metric Sets, Temporality, Histograms and Metric Definitions
summary: The TEL-MET rows for choosing metrics per use case, one duration histogram per operation, temporality, bucket sets, thresholds that match bucket boundaries, batch last success, CI measures and their denominators, GenAI metric names and claims from opt-in usage data
---

# Metric Sets, Temporality, Histograms and Metric Definitions

Owns which metrics a tool defines and how they are shaped: the written metric-set row, one histogram per operation family, temporality, bucket boundaries, thresholds, batch last-success gauges, CI rates with named denominators, GenAI metric names and the wording of claims from usage data. The per-use-case tables themselves are `metric-sets.md`. Names, units and cardinality are the TEL-ATTR and TEL-SIG rows (`vocabulary.md`, `signals.md`). Whether a process may keep an in-process meter at all is TEL-SIG-02. Dashboards, alert rules and queries over these metrics are the `telemetry-dashboards` rule.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Choosing Metrics](#choosing-metrics) · [Temporality and Buckets](#temporality-and-buckets) ·
[Batch, CI and Claims](#batch-ci-and-claims) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. Re-check a row when a source below changes status, or after 6 months.

| Fact | Value (as of 2026-12) | Source and source date | Rows |
|---|---|---|---|
| HTTP request duration | Stable, unit `s`, advised buckets 0.005 to 10 s | [semconv HTTP metrics](https://opentelemetry.io/docs/specs/semconv/http/http-metrics/), read 2026-12-04 | 04 |
| CI/CD metrics | `cicd.pipeline.run.duration`, `.active`, `.errors`, `cicd.worker.count`, `cicd.system.errors` are Release Candidate. No queue, retry or attempt metric or attribute exists | [semconv CI/CD metrics](https://opentelemetry.io/docs/specs/semconv/cicd/cicd-metrics/), read 2026-12-04 | 07, 08 |
| GenAI conventions | Own repository, release v0.1.0 (2026-11-21), every metric `development`. `gen_ai.client.token.usage` was removed | [semantic-conventions-genai v0.1.0](https://github.com/open-telemetry/semantic-conventions-genai/releases/tag/v0.1.0) | 09 |
| Prometheus delta ingestion | `otlp-native-delta-ingestion` is "very early stage"; the separate `otlp-deltatocumulative` flag exists | [feature flags](https://prometheus.io/docs/prometheus/latest/feature_flags/), read 2026-12-04 | 03 |
| Prometheus native histograms | Stable from v3.8.0; scraping them needs `scrape_native_histograms` from v3.9 | [native histograms](https://prometheus.io/docs/specs/native_histograms/), read 2026-12-04 | 04 |
| DORA | Five metrics; rework rate added, time to restore replaced by failed deployment recovery time | [dora.dev](https://dora.dev/guides/dora-metrics/), page updated 2026-01-05 | `metric-sets.md` |
| Bucket evidence | On 431 runs of a public CI repository (November 2026) the HTTP advised set reported CI job p50 and p95 as 10.0 s against a true 43.0 s and 508.5 s. A base-2 exponential histogram at scale 3 erred about 4.3 percent | measured 2026-12-04 | 04 |
| CI denominators | On the same 431 runs "latest" hid 27 of 111 first-attempt failures (19.49 percent against 25.75 percent), `filter=all` turned 44 rerun runs into 79 failed rows, and one dataset gave a flake rate of 6.5, 10.2, 14.8, 25 or 65 percent by denominator | measured 2026-12-04 | 07, 08 |
| Bucket sets `B_fast`, `B_long`, `B_queue`, `exp3` | **pinned** program choices, not spec values. An adopter overrides once, with a reason beside the boundaries | none | 04 |

## Source Lists

A grep over an empty list prints nothing, which reads as a pass. Define the lists once, run the canary, then the blocks. Run from the repository root.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
nomd() { git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' "$@"; }
docs() { git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' "$@"; }
# canary: any output means a list is empty
nomd | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: nomd lists nothing" }'
docs | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: docs lists nothing" }'
```

## Choosing Metrics

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-MET-01 | Before adding an instrument, write its metric-set row. A row states the use case and method (RED plus USE, per-invocation record, pipeline SLIs, DORA), the question, name, instrument, unit, dimensions with value counts (TEL-SIG-04), temporality, bucket set, the source signal, and whether the metric is new or derivable from records already emitted. | RED applied to a CLI, and dashboards built on data nobody emits. | see block TEL-MET-01 | SHOULD |
| TEL-MET-02 | One duration histogram per operation family carries count, error ratio and latency. The error ratio is `error.type` on that histogram (TEL-ATTR-08). Never add a counter, from the SDK or from a Collector `count` or `signal_to_metrics` connector, that counts what the histogram's `_count` already counts. | Duplicate counters drift apart and double the series. A histogram without `error.type` forces a second counter. | see block TEL-MET-02 | SHOULD |
| TEL-MET-09 | Use GenAI metric names from one pinned `semantic-conventions-genai` release (v0.1.0, 2026-11-21, every metric `development`, as of 2026-12). State that version in the metric table and in every dashboard description that queries `gen_ai_`. The pin itself is TEL-AGENT-01. In-process agents emit `gen_ai.invoke_agent.duration`; clients of a remote agent emit `gen_ai.client.invoke_agent.duration`. Never write `gen_ai.client.token.usage` or `gen_ai.token.type`. Cost per task and turn latency are query-time derivations (token counters joined to a dated price table; spans). Never invent a `gen_ai.*cost*` or `gen_ai.*turn*` name. | v0.1.0 removed and renamed the token and duration metrics. No GenAI cost or turn metric exists: a search of both model files for `cost` finds nothing. | see block TEL-MET-09 | MUST |

```sh
# TEL-MET-01: the tool's telemetry doc has a table with Question, Source and New/derived headers. Expect 1 line or more
docs | xargs -0 -r grep -l -E -e '^[|].*Question.*[|].*Source.*[|].*New/derived' --
# TEL-MET-02: Collector configs with a connector, then a derived counter named like a count of invocations. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' | xargs -0 -r grep -l -s -E -e 'signal_to_metrics' -e 'connectors:' -- | tr '\n' '\0' | xargs -0 -r grep -n -H -s -E -e "^ *(- +name: *[\"']?)?[a-z0-9_.]+[.](invocations|errors|count|total)[\"']?:? *$" --
# TEL-MET-09 (a): banned GenAI names outside Markdown (documents that quote the banned names). Prints nothing
nomd | xargs -0 -r grep -n -H -s -E -e 'gen_ai[._]client[._]token[._]usage' -e 'gen_ai[.]token[.]type' -e 'gen_ai[a-z_.]*[._](cost|turn)([._]|$|[^a-z])' --
# TEL-MET-09 (b): dashboards that query gen_ai_ without naming the pinned release. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/dashboards/**/*.json' | xargs -0 -r grep -l -s -F -e 'gen_ai_' -- | tr '\n' '\0' | xargs -0 -r grep -L -F -e 'semantic-conventions-genai v' --
```

## Temporality and Buckets

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-MET-03 | Where a process keeps an in-process meter (TEL-SIG-02 lists services, batch jobs, the desktop main process and agent servers), choose temporality by lifetime: cumulative for a long-running service, delta for batch jobs, the desktop main process and per-run exporters; a task-scoped agent run keeps no meter. **Put a Collector `delta_to_cumulative` processor in front of every Prometheus exporter that receives delta metrics.** Never depend on Prometheus `otlp-native-delta-ingestion` ("very early stage", as of 2026-12). | A cumulative stream from a process that exits is a single point from zero. Native delta ingestion is experimental. A Prometheus target given delta points shows a gauge that resets on every push. | see block TEL-MET-03 | MUST (the `delta_to_cumulative` clause), SHOULD (the rest) |
| TEL-MET-04 | Choose histogram boundaries per use case. Use `B_fast` (0.005 to 120 s) for CLI, library and dependency calls, `B_long` (1 s to 8 h) for CI jobs, builds, batch and agent tasks, and `B_queue` (0.5 s to 1 h) for waits. Use base-2 exponential at scale 3 only when every hop to the query engine keeps it. Never apply the HTTP advised set or the SDK default (unitless 0 to 10000) to a duration that can exceed 10 s. | The HTTP set reported CI p50 and p95 as 10.0 s against a true 43.0 s and 508.5 s (see Dates and Versions). | see block TEL-MET-04 | SHOULD (review) |
| TEL-MET-05 | Every threshold used by an SLO, alert or ratio panel (`le="X"`) is an explicit bucket boundary of that histogram. | A missing boundary returns an empty series, so the panel or SLO shows no data, or it interpolates silently (11.0 s against an exact 9.767 s). | see block TEL-MET-05 | SHOULD (review) |

The three sets, in seconds. `B_fast` = 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120. `B_long` = 1, 5, 10, 30, 60, 120, 300, 600, 1200, 1800, 3600, 7200, 14400, 28800. `B_queue` = 0.5, 1, 2, 5, 10, 30, 60, 120, 300, 600, 1800, 3600. `exp3` = base-2 exponential, scale 3, `MaxSize` 160. A service SLO threshold joins the HTTP advised set as a boundary (`HTTP+T` in `metric-sets.md`).

```sh
# TEL-MET-03 (a): the experimental delta ingestion flag, outside Markdown. Prints nothing
nomd | xargs -0 -r grep -n -H -s -E -e 'otlp-native-delta-ingestion' --
# TEL-MET-03 (b): where delta is chosen. Batch and agent launchers should show delta (review)
nomd | xargs -0 -r grep -n -H -s -E -e 'OTEL_EXPORTER_OTLP_METRICS_TEMPORALITY_PREFERENCE' --
# TEL-MET-03 (c): the MUST clause. Collector configs with a Prometheus exporter and no delta_to_cumulative. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' | xargs -0 -r awk -- 'FNR == 1 { if (f && h && s && !l) print f; f = FILENAME; h = s = l = 0; sec = "" } /^[A-Za-z]/ { sec = $1 } sec == "exporters:" && /^ +prometheus(remotewrite)?(\/[a-z0-9_-]+)?:/ { h = 1 } /^service:/ { s = 1 } /delta_to_cumulative/ { l = 1 } END { if (f && h && s && !l) print f }'
# TEL-MET-04: every bucket declaration. The top boundary is at least the table's maximum expected duration (review)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.md' ':(glob)**/*.y*ml' ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.go' ':(glob)**/*.cs' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' | xargs -0 -r grep -n -H -s -E -e 'ExplicitBucket' -e 'explicit_bucket_boundaries' -e 'with_boundaries' -e 'boundaries *[:=]' -e 'buckets: *[[]' --
# TEL-MET-05: every threshold in dashboards, rules and SLOs, including regex matchers. Diff it against the metric-set row's boundaries (review)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/dashboards/**' ':(glob)**/rules/**' ':(glob)**/slo/**' | xargs -0 -r grep -o -H -s -E -e 'le=~?\\?"[0-9.]+' -- | sort -u
```

## Batch, CI and Claims

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-MET-06 | A batch job or scheduled pipeline exports its last-success Unix timestamp as a gauge (`<ns>.job.last_success.timestamp`), plus run duration, items by result, and the timestamp of its newest output. It exports timestamps, never ages, and is watched by TEL-DASH-10. The metric-set doc lists every batch job. | "The key metric of a batch job is the last time it succeeded" ([Prometheus](https://prometheus.io/docs/practices/instrumentation/)). An age frozen at export time is wrong at query time. | see block TEL-MET-06 | SHOULD |
| TEL-MET-07 | Compute CI measures from the provider's job and attempt rows. Queue time is `started_at - created_at` over jobs with `conclusion IN ('success','failure')` only. Key runs by (run id, attempt) and jobs by (run id, attempt, job name). Never count raw rows of `filter=all`, and never take a failure rate from `filter=latest`. | Skipped jobs carry negative durations; `all` multiplied 44 rerun runs into 79 failed rows; `latest` hid 27 of 111 first-attempt failures. | see block TEL-MET-07 | MUST |
| TEL-MET-08 | Every CI ratio names its denominator in its name: `rerun_rate_runs`, `retry_load_attempts`, `first_attempt_failure_rate`, `flake_cured_runs_share`, `first_failure_cure_share`. Flake is a first-attempt failure followed by a final success on the same revision, keyed by run id, and reported as a lower bound. Attempt never appears on metrics (TEL-CI-09, TEL-SIG-03): first-attempt rates come from records or spans keyed by (run id, attempt). | The same data gave 10.2, 14.8, 25 and 65 percent. An unnamed denominator makes every comparison wrong. | see block TEL-MET-08 | SHOULD |
| TEL-MET-10 | Label every usage-analytics result "opted-in cohort". Never claim totals, installs, market share, adoption of the whole user base, "nobody uses X" from absence, causes, trends across a change of consent default or wording, or anything about offline hosts. Public adoption claims route to `MKT-MEAS-14`. | Users who opt out never appear; counters show that something happens, not why ([Cox](https://research.swtch.com/telemetry-uses)). | see block TEL-MET-10 | CONSIDER |

```sh
# TEL-MET-06 (a): files that mention last_success, to compare with the batch-job list in the metric-set doc (review)
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' | xargs -0 -r grep -l -s -E -e 'last_success' --
# TEL-MET-06 (b): an age exported as a value. Hits must be values recomputed at query or scrape time (review)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.go' ':(glob)**/*.ts' ':(glob)**/*.y*ml' | xargs -0 -r grep -n -H -s -E -e '[._]age(_seconds)?([^[:alnum:]_]|$)' --
# TEL-MET-07 (a): SQL files that read created_at and never filter to executed jobs. Prints nothing (Python that computes queue time is a review item)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sql' | xargs -0 -r grep -l -s -E -e 'created_at' -- | tr '\n' '\0' | xargs -0 -r grep -L -i -E -e "conclusion *in *[(] *['\"]success['\"] *, *['\"]failure['\"] *[)]" --
# TEL-MET-07 (b): a single-line GROUP BY on the run id without the attempt. Prints nothing (a multi-line GROUP BY is a review item)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sql' | xargs -0 -r grep -n -H -s -i -E -e 'group by[^;]*run_id' -- | grep -v -i -e attempt
# TEL-MET-08: ratio names that do not end in their denominator. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sql' ':(glob)**/dashboards/**' ':(glob)**/rules/**' | xargs -0 -r grep -o -H -s -i -E -e '[a-z_]*(flake|rerun|retry|cure)[a-z_]*(rate|ratio|pct|share)[a-z_]*' -- | grep -v -E -e '_(runs|attempts|failures?)(_|$)' -e 'rate_limit'
# TEL-MET-10: totals claims in usage reports, then reports that never say opted-in. Both print nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/usage*/**/*.md' ':(glob)**/dashboards/**' | xargs -0 -r grep -n -H -s -i -E -e '(all|total) users' -e 'market share' -e 'nobody uses' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/usage*/**/*.md' | xargs -0 -r grep -L -s -i -E -e 'opted-in' --
```

## What Agents Get Wrong Here

1. **Habit instead of a table.** RED on a CLI, a per-invocation counter beside a histogram, instruments added before any metric-set row exists (TEL-MET-01, TEL-MET-02).
2. **Stale vocabulary from training data.** `gen_ai.client.token.usage`, `gen_ai.token.type`, a `cicd.pipeline.run.attempt` attribute, the HTTP duration in milliseconds, a Collector `otlphttp` alias. Pin the release, then check the name (TEL-MET-09, TEL-ATTR-06).
3. **Copied single-instance advice.** HTTP buckets on CI durations, a fixed `[5m]` window, a threshold that is not a bucket boundary, cumulative temporality from a process that exits, a delta stream into Prometheus (TEL-MET-03, TEL-MET-04, TEL-MET-05).
4. **Wrong denominator or key.** A failure rate from the latest attempt, raw `filter=all` rows, reruns grouped by trace id, a flake "rate" with no denominator in its name (TEL-MET-07, TEL-MET-08).
5. **Cardinality by convenience.** Run id, attempt, OS or caller as metric labels "for debugging". Splits by OS and by caller come from the record store, never from metric dimensions (TEL-SIG-03, TEL-SIG-04, TEL-CI-09).
6. **Ages instead of timestamps.** A gauge holding "seconds since success" is wrong the moment it is read. Export the timestamp (TEL-MET-06).
7. **Overclaiming from opt-in data.** "N percent of users", "nobody uses X" (TEL-MET-10).
