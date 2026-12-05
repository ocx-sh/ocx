---
title: Querying Exported Telemetry
summary: The TEL-QRY rows for reading Collector JSON with DuckDB and for PromQL, LogQL and TraceQL, the storage ladder, what each engine can answer, the twelve shipped SQL recipes with golden outputs, the no-backend report command and the recipe catalogue
---

# Querying Exported Telemetry

Owns how exported telemetry is read: the storage ladder, the DuckDB views over Collector file-exporter JSON, the twelve SQL recipes and their golden outputs, the query-language recipes for a Prometheus, Loki and Tempo class backend, and the anti-patterns that return nothing or nonsense without an error. Which metrics exist is `metric-sets.md` and `metrics.md` in `telemetry-quality-reference` (TEL-MET). Dashboard JSON and alert rules are `dashboards.md` and `alerts.md` (TEL-DASH). The names recipes read (TEL-ATTR, TEL-SIG) and the CI keys (TEL-CI) belong to `telemetry-quality`.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Storage Ladder and Engines](#storage-ladder-and-engines) · [Reading Collector JSON](#reading-collector-json) ·
[Query-Language Rows](#query-language-rows) · [Recipes and Goldens](#recipes-and-goldens) ·
[Backend Recipes](#backend-recipes) · [No-Backend Report](#no-backend-report) ·
[What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. The golden outputs were produced by the pinned DuckDB binary (version 1.5.6 as of 2026-12) on the regenerated fixture. Re-check a row when an engine below changes minor version, or after 6 months.

| Fact | Value (as of 2026-12) | Source and source date | Rows |
|---|---|---|---|
| DuckDB pin | 1.5.6, the newest 1.x release in the tool index, pinned in the project's tool lock; every golden starts `-- duckdb 1.5.6`. Recipes also ran on 2.0.1 in earlier measurements | tool index, read 2026-12-04 | 11 |
| DuckDB `otlp` extension | Docs matrix lists 1.5.5, 1.5.6, 2.0.0, 2.0.1. The binary repository served 1.4.1 to 2.0.1 (HTTP HEAD 200; 1.4.0 and 1.3.2 returned 404). "File reads are capped at 100 MB each". The docs page contradicts itself on gRPC. `views-ext.sql` needs `INSTALL ... FROM community`, so it is outside the golden run (did not run: network) | [extension page](https://duckdb.org/community_extensions/extensions/otlp), measured 2026-12-04 | 04 |
| DuckDB JSON | `maximum_object_size` default 16777216 (documented). On 2.0.1 `x -> ...` lambdas fail with `Deprecated lambda arrow (->) detected`; write `lambda x: ...` (measured, no doc checked) | [loading JSON](https://duckdb.org/docs/2.0/data/json/loading_json.html), measured 2026-12-04 | 02 |
| Collector file exporter | Alpha. One JSON line per batch; rotation default 100 MB. Collector 0.166.0 logged that the `otlphttp` alias is deprecated for `otlp_http` | [exporter README](https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/exporter/fileexporter), measured 2026-12-04 | 04, 11 |
| Prometheus | 3.16.0: `info()` sits behind `--enable-feature=promql-experimental-functions`; native histograms stable from 3.8.0 | [OTel guide](https://prometheus.io/docs/guides/opentelemetry/), measured 2026-12-04 | 09 |
| Loki | 3.7.10 (otel-lgtm 0.41.2): `eventName` absent from structured metadata and the body empty, measured in one rig with no doc source. The docs say every LogRecord field except body and timestamps becomes structured metadata, which implies it is kept | [Loki OTLP](https://grafana.com/docs/loki/latest/send-data/otel/), measured 2026-12-04 | 10 |
| Tempo | 3.1.1 (otel-lgtm 0.41.2): back-dated spans unsearchable for about 15 minutes; TraceQL metrics returned HTTP 500 (UNVERIFIED, 2026-12-04, T5 to T7) | [TraceQL metrics](https://grafana.com/docs/tempo/latest/operations/traceql-metrics/), measured 2026-12-04 | none |
| otel-lgtm scope | "development, demo, and testing environments" | [docker-otel-lgtm](https://github.com/grafana/docker-otel-lgtm), v0.41.2 | 01 |
| Measured scale | 605 requests were 605 lines; a 126 MB file read through `read_json` in 4.9 s; 94 MB took 5.5 to 6.2 s; a scan of 80,546 Parquet rows took 4 ms | measured 2026-12-04 | 01 |
| ClickHouse rung threshold | unverified: a heuristic, so the rung is CONSIDER | none | 01 |

## Source Lists

A grep over an empty list prints nothing, which reads as a pass. Define the lists once, run the canary, then the blocks. Run from the repository root.

```sh
CHECKS=.claude/skills/telemetry-dashboards-reference/checks
QUERY_DIR=.claude/skills/telemetry-dashboards-reference/queries
# DUCKDB must be one path or name, never a command with arguments. Take the pinned path from the toolchain: DUCKDB=$(command -v duckdb)
# (a `tool:<version>` launcher form is not a path; the pin comes from the toolchain file)
DUCKDB=${DUCKDB:-duckdb}
nomd() { git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' "$@"; }
sql() { git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sql' ':(exclude,glob).agents/**' "$@"; }
pql() { git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.promql' ':(glob)**/dashboards/**' ':(glob)**/rules/**' ':(exclude,glob).agents/**' "$@"; }
# canary: any output means a list is empty
sql | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: sql lists nothing" }'
nomd | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: nomd lists nothing" }'
```

## Storage Ladder and Engines

Climb on a named trigger, not on volume. The first limit measured was the 100 MB per-file cap of the `otlp` extension, not data volume.

| Rung | Store | Move up when | Evidence |
|---|---|---|---|
| 0 | Collector file exporter JSONL; `jq` | a question needs an aggregate, join or percentile | 605 requests = 605 lines |
| 1 | DuckDB over the JSONL (`read_otlp_*` up to 100 MB per file, else `read_json`) | repeated scans exceed about 10 s, history reaches beyond days, or a second reader appears | cap reproduced |
| 1b | Parquet (DuckDB `COPY`) | as rung 3 | scan of 80,546 rows in 4 ms |
| 2 | A Prometheus, Loki and Tempo class backend beside the SQL path | the first alert rule, or the first live dashboard a team shares; never for volume alone | the recipes below |
| 3 | A column store (ClickHouse) for the SQL path | several concurrent SQL users, retention in months, interactive dashboards over SQL | schema read, not run: CONSIDER |

| Question class | SQL over files | PromQL | LogQL | TraceQL |
|---|---|---|---|---|
| Counts, error rate, version split | yes, exact | yes if the label is promoted; `increase` is approximate | yes, exact | no |
| Percentiles | exact | interpolated from buckets | exact (`unwrap`) | exact in search; metrics UNVERIFIED |
| Critical path, regression between commits, flake | yes (Q04, Q06, Q07) | no | no | partial: finds roots and failures, cannot join attempts |
| Join usage records to CI spans, manifest check | yes (Q10, Q12) | no | no | no |
| Live dashboard, alerting | no (a static report and a SQL assertion only) | yes | yes | search UI |

## Reading Collector JSON

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-QRY-01 | Climb the storage ladder only on a named trigger. Rung 1 is files plus an SQL engine. Rung 2 adds a Prometheus, Loki and Tempo class backend at the first alert rule or the first live dashboard shared by a team. Rung 3 moves the SQL path to Parquet when history exceeds days or a second reader appears, and to a column store for many concurrent users or retention in months. Keep the SQL rung for regression, flake, critical-path and manifest questions at every rung. Never run `grafana/otel-lgtm` as a production backend. | Only SQL answered Q04, Q06, Q07, Q10 and Q12. Its README limits it to development, demo and testing. | see block TEL-QRY-01 | SHOULD |
| TEL-QRY-02 | Read Collector JSON with `read_json(..., format='newline_delimited', maximum_object_size=134217728, columns={...})`, where the explicit schema pins the three container levels and ends at `JSON[]`. Never auto-detect OTLP JSON (`read_json_auto`, `read_ndjson` without `columns`, `auto_detect=true`). | Auto-detect fails (`Could not find key "traceId" in struct`) once one optional field is absent. The default object cap is 16 MiB, and one line is one batch. | see block TEL-QRY-02 | MUST |
| TEL-QRY-03 | Prefix every dotted path given to `json_extract`, `json_extract_string` or `->` and `->>` with `$.`. Read one literal key that contains dots through the `attr(j, 'a.b.c')` macro of `views-json.sql` (a quoted path), or keep a bare string for that one key and mark the line with a trailing `-- literal-key` comment. | `json_extract(x, 'histogram.aggregationTemporality')` returned NULL silently and emptied two views. | see block TEL-QRY-03 | MUST |
| TEL-QRY-04 | Use the DuckDB `otlp` extension's `read_otlp_*` only on files of at most 100 MB, set the file exporter's `rotation.max_megabytes` to 64 or less wherever the extension reads, and pin the extension's DuckDB version. Above the cap use TEL-QRY-02. | Reproduced: `File ... is too large (125721518 bytes). Maximum supported size is 100MB.` The exporter rotates at 100 MB by default, so files sit exactly at the cap. | see block TEL-QRY-04 | MUST |
| TEL-QRY-05 | Deduplicate spans on `(trace_id, span_id)` before any count, sum or percentile. Only the duplicate check reads the raw view. Records use the dedup key of TEL-RUN-12. | One retried batch turned 741 distinct spans into 761 rows on the shipped fixture. | see block TEL-QRY-05 | MUST |
| TEL-QRY-06 | Group reruns by run id, never by trace id. Each attempt is its own trace with a link (TEL-CI-01). | Grouping by trace id counts every rerun as an independent run, so flake reads zero. | see block TEL-QRY-06 | MUST |
| TEL-QRY-07 | Label every percentile with its provenance: "exact" from records or spans (`quantile_cont`, LogQL `unwrap`, TraceQL `duration`), "interpolated" from buckets (`histogram_quantile`, Q11). Report no p95 from fewer than 10 samples. | Measured: one command's p95 was 9.767 s exact against 11.0 s from buckets. | see block TEL-QRY-07 | SHOULD |

```sh
# TEL-QRY-01: otel-lgtm outside dev, test and docs paths. Prints nothing
nomd | xargs -0 -r grep -l -s -F -e 'grafana/otel-lgtm' -- | grep -v -E -e '(^|/)(dev|test|tests|docs)/'
# TEL-QRY-02 (a): auto-detection. Prints nothing
sql | xargs -0 -r grep -n -H -s -E -e 'read_json_auto[(]' -e 'auto_detect *= *true' --
# TEL-QRY-02 (b): files that call read_json without an explicit schema, then without the object cap. Both print nothing (per file, not per call)
sql | xargs -0 -r grep -l -s -E -e 'read_(nd)?json[(]' -- | tr '\n' '\0' | xargs -0 -r grep -L -E -e 'columns *=' --
sql | xargs -0 -r grep -l -s -E -e 'read_(nd)?json[(]' -- | tr '\n' '\0' | xargs -0 -r grep -L -E -e 'maximum_object_size' --
# TEL-QRY-03: a dotted path without $. or a literal-key mark. Prints nothing
sql | xargs -0 -r grep -n -H -s -E -e "json_extract(_string)?[(].*, *'[A-Za-z][A-Za-z0-9_]*[.][A-Za-z]" -e "->>?'[A-Za-z][A-Za-z0-9_]*[.][A-Za-z]" -- | grep -v -F -e 'literal-key'
# TEL-QRY-04 (a): files that use the extension. Only where this lists a file, run (b)
sql | xargs -0 -r grep -l -s -F -e 'read_otlp_' --
# TEL-QRY-04 (b): Collector configs with a file exporter and no rotation cap. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' | xargs -0 -r grep -l -s -E -e '^ *file(/[A-Za-z0-9_-]+)?: *([{]|$)' -e 'fileexporter' -- | tr '\n' '\0' | xargs -0 -r grep -L -F -e 'max_megabytes' --
# TEL-QRY-05: files that read the raw view, other than the views and the duplicate check. Prints nothing
sql | xargs -0 -r grep -l -s -F -e 'spans_raw' -- | grep -v -E -e '(views[^/]*|q[0-9]+-expected-count)[.]sql$'
# TEL-QRY-06: a rerun or flake query that groups by trace id (single-line clauses). Prints nothing
sql | xargs -0 -r grep -l -s -i -E -e 'rerun' -e 'flake' -- | tr '\n' '\0' | xargs -0 -r grep -n -H -s -i -E -e 'group by[^;]*trace_id' --
# TEL-QRY-07: files that compute a p95 with no n >= 10 guard. Prints nothing
sql | xargs -0 -r grep -l -s -E -e 'quantile_cont[(][^)]*0[.]95' -- | tr '\n' '\0' | xargs -0 -r grep -L -i -E -e 'having +count[(][*][)] *>= *10' -e 'having +n *>= *10' --
```

## Query-Language Rows

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-QRY-08 | On metrics that come from short-lived processes, never use a bare instant selector. Read since-start totals with `last_over_time(x[w])`. Treat `increase()` over a window as approximate, because it misses each series' first sample. Take exact counts from records. | Measured on a rig with one data point per invocation: the instant selector was empty 5 minutes after the last sample; `increase` gave 148.9 against a true 162. | see block TEL-QRY-08 | MUST |
| TEL-QRY-09 | Promote `service.version` and `deployment.environment.name` to labels at the OTLP receiver (Prometheus `promote_resource_attributes`) instead of joining `target_info`. Never join `target_info` on `job` for a tool whose metrics carry no `service.instance.id`, which TEL-SIG-03 forbids for short-lived processes. `info()` needs `--enable-feature=promql-experimental-functions` (as of 2026-12). | Measured: HTTP 422 `found duplicate series for the match group {job="example"}`; `info()` without the flag fails with `function "info" is not enabled`. | see block TEL-QRY-09 | MUST |
| TEL-QRY-10 | In LogQL, select OTLP events with a structured-metadata presence filter (`\| com_example_command_name != ""`), never by event name. Compute ratios with `/ on () group_left`, never `scalar()`. Compute weighted means as `sum(sum_over_time(...)) / sum(count_over_time(...))`. | Measured in one rig, no doc source: on Loki 3.7.10 `eventName` was absent from structured metadata and the body empty, so the filter matched nothing. Repro: `logcli query '{service_name="example"} \| event_name != ""'` returns empty. `scalar()` was a parse error. `avg_over_time` returned 68 series. | see block TEL-QRY-10 | SHOULD |

```sh
# TEL-QRY-08: a bare selector on a count or total series of the tool (adapt the prefix to the tool). Prints nothing
pql | xargs -0 -r grep -n -H -s -E -e '(example|sample)_[a-z_]+_(count|total)([^[:alnum:]_]|$)' -- | grep -v -E -e '[[]' -e 'last_over_time' -e 'label_values'
# TEL-QRY-09: target_info without the instance id. Prints nothing
pql | xargs -0 -r grep -n -H -s -F -e 'target_info' -- | grep -v -E -e 'service_instance_id' -e 'service[.]instance[.]id'
# TEL-QRY-10: an event-name selector, or scalar() over a count. Prints nothing (LogQL in Markdown fences is a review item, never a grep over *.md)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.logql' | xargs -0 -r grep -n -H -s -i -E -e '[{] *event_?name *=' -e 'scalar[(]count_over_time' --
```

## Recipes and Goldens

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-QRY-11 | Ship a query recipe only with its fixture input, the exact command, the engine version and the observed output. CI re-runs every shipped recipe on the fixture and diffs it against the golden output, and does so again on every engine or Collector upgrade. Regenerate goldens only with the pinned binary, never by hand and never from another engine. | 4 of 12 recipes failed on first run (`Cannot mix aggregates`, an ambiguous column, `UNNEST` in `GROUP BY`, a silent NULL). The file exporter is Alpha and its field names may change. | see block TEL-QRY-11 | MUST |

```sh
# TEL-QRY-11 (a): a golden whose first line is not "-- duckdb <version>". Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/queries/expected/*.txt' | xargs -0 -r awk 'FNR == 1 && $0 !~ /^-- duckdb [0-9]+[.][0-9]+/ { print FILENAME }'
# TEL-QRY-11 (b): a recipe with no golden beside it. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/queries/q[0-9][0-9]-*.sql' ':(glob)**/queries/expected/*.txt' | tr '\0' '\n' | awk -F/ '{ n = $NF; sub(/[.](sql|txt)$/, "", n); if ($0 ~ /expected\//) g[n] = 1; else r[n] = 1 } END { for (k in r) if (!(k in g)) print "no golden: " k }'
# TEL-QRY-11 (c): the run. Prints "recipes ok", or "did not run: duckdb absent" when the binary is missing
python3 -I "$CHECKS"/run_recipes.py --duckdb "$DUCKDB" "$QUERY_DIR"
```

`run_recipes.py` regenerates the fixture (seed 42, fixed clock) into a temporary directory with `queries/fixture/gen.py`, then runs `duckdb -csv`, the views and each recipe once, and diffs every output below its header against `expected/`. `--update` rewrites the goldens and `fixture/manifest.csv`; use it only after a reviewed recipe change or engine upgrade, and read the diff. The generator writes the shape of a Collector file exporter (`fixture/collector.yaml` is that Collector); generated `*.jsonl` is never committed. The fixture has two fictional tools, `example` (`com.example.`, `example_`) and `sample` (`org.sample.`, `sample_`).

`gen.py` and `fetch_jobs.py` are a fixture builder and a fetch tool and have no `--self-test`; the `run_recipes.py` golden run exercises `gen.py`. To run one recipe by hand, generate the fixture into a data directory, load the views, then read the recipe:

```sh
DATA=$(mktemp -d); python3 -I "$QUERY_DIR"/fixture/gen.py --out "$DATA" --end-epoch 1796342400
duckdb -csv -init /dev/null -cmd "SET VARIABLE data_dir='$DATA';" -cmd ".read $QUERY_DIR/views-json.sql" -c ".read $QUERY_DIR/q03-duration-percentiles.sql"
```

| ID | Question answered | Engine | File | Status |
|---|---|---|---|---|
| V-JSON | Canonical views `spans_raw`, `spans`, `logs`, `hist`, `sums`, `gauges` over `read_json` with an explicit schema, and the `attr()` macro. Array and kvlist attributes stay JSON; omitted proto3 defaults read as `is_monotonic` false and `temporality` 0. exponentialHistogram metrics have no view and produce no rows | DuckDB | `views-json.sql` | run, golden |
| V-EXT | The same views over `read_otlp_*` (files up to 100 MB) | DuckDB with the `otlp` extension | `views-ext.sql` | did not run: needs the network |
| Q01 | Command count by tool version | DuckDB | `q01-count-by-version.sql` | run, golden |
| Q02 | Error rate by `error.type` | DuckDB | `q02-error-rate.sql` | run, golden |
| Q03 | Exact p50 and p95 per command, n at least 10 | DuckDB | `q03-duration-percentiles.sql` | run, golden |
| Q04 | Critical path of one pipeline trace. Optional: needs job spans. The predecessor is a heuristic without dependency links | DuckDB | `q04-critical-path.sql` | run, golden |
| Q05 | Slowest steps across runs. A test run reads through it too | DuckDB | `q05-slowest-steps.sql` | run, golden |
| Q06 | Step regression between two commits (interquartile ranges do not overlap, n at least 5). Report `ratio` beside the flag: a small regression with a wide spread may not flag | DuckDB | `q06-regression.sql` | run, golden |
| Q07 | Rerun and flake rate by failing step, a lower bound named by its denominator (runs) | DuckDB | `q07-rerun-flake.sql` | run, golden |
| Q08 | Cache hit against miss duration, joined by the invocation id (TEL-ATTR-03). Optional: needs package records or build spans | DuckDB | `q08-cache-hit-vs-miss.sql` | run, golden |
| Q09 | CI against human split on one tool's CI marker; the adopter parameterises the names | DuckDB | `q09-ci-vs-human.sql` | run, golden |
| Q10 | Expected-count check against `fixture/manifest.csv` and the duplicate-span check | DuckDB | `q10-expected-count.sql` | run, golden |
| Q11 | p95 from delta histogram buckets, interpolated like Prometheus (compare Q03) | DuckDB | `q11-histogram-p95.sql` | run, golden |
| Q12 | Join CI spans to usage records by run id, attempt and job, no trace id | DuckDB | `q12-run-id-join.sql` | run, golden |
| Q13 | Agent token spend: delta token counters times the dated `fixture/prices.csv` (fictional USD per million tokens, by `gen_ai.request.model`), per model and in total, with cost per task. Cost is a query-time derivation (TEL-MET-09), never a metric | DuckDB | `q13-agent-cost.sql` | golden written by hand, did not run: no DuckDB binary here; UNVERIFIED (2026-12-04) until `run_recipes.py` passes |
| M0 to M6 | CI over the GitHub API: rerun rate, queue time, duration, first-attempt against final failure, rerun lag. Input comes from `fetch_jobs.py`; named denominators (TEL-MET-07, TEL-MET-08) | DuckDB | `ci-github-api.sql` | run on three synthetic rows only; job-level flake from the API is UNVERIFIED (2026-12-04, HTTP 502 on attempt 2 and later job lists) |

## Backend Recipes

Written for the shipped fixture's names after the Prometheus and Loki translation (`.` becomes `_`). Status is as measured on a Prometheus, Loki and Tempo test rig on 2026-12-04; the rewritten text was not re-run here (did not run: no Prometheus, Loki or Tempo available). Mark an anti-pattern in a query file with a comment, never ship one unmarked.

| ID | Question | Query | Status |
|---|---|---|---|
| P1a | Command count by version | `sum by (job, service_version) (last_over_time(example_command_duration_seconds_count[2h]))` | verified on the rig |
| P1b | Same with `increase` | `sum by (job, service_version) (increase(example_command_duration_seconds_count[2h]))` | anti-pattern: undercounts (148.9 against 162) |
| P1c | Same as an instant selector | `sum by (job, service_version) (example_command_duration_seconds_count)` | anti-pattern: empty after 5 minutes |
| P1d | Join to `target_info` on `job` | `sum by (job) (last_over_time(example_command_duration_seconds_count[2h])) * on (job) group_left (service_version) target_info` | anti-pattern: empty, then HTTP 422 |
| P1e | `info()` enrichment | `sum by (job, service_version) (info(last_over_time(example_command_duration_seconds_count[2h]), {service_version=~".+"}))` | anti-pattern: fails without the feature flag |
| P1f | Count by promoted `service_version` | `count by (service_version) (last_over_time(example_command_duration_seconds_count[2h]))` | verified, ship |
| P2 | Error rate by `error.type` | `sum by (error_type) (last_over_time(example_command_duration_seconds_count{error_type!=""}[2h])) / ignoring (error_type) group_left sum(last_over_time(example_command_duration_seconds_count[2h]))` | verified |
| P3 | p95 per command from buckets (interpolated, TEL-QRY-07) | `histogram_quantile(0.95, sum by (le, com_example_command_name) (last_over_time(example_command_duration_seconds_bucket[2h])))` | verified, equals Q11 |
| P5 | Cache hit ratio | `sum(last_over_time(example_cache_lookups_total{com_example_cache_result="hit"}[2h])) / sum(last_over_time(example_cache_lookups_total[2h]))` | verified |
| P4 | Agent token spend over the range at a stated price (USD per million tokens, here 3 and 15; keep the price in the query text and date it) | `sum(increase(gen_ai_client_inference_usage_input_tokens_total[$__range])) / 1e6 * 3 + sum(increase(gen_ai_client_inference_usage_output_tokens_total[$__range])) / 1e6 * 15` | did not run: no Prometheus here; UNVERIFIED (2026-12-04); one price per query, so split by `gen_ai_request_model` and use Q13 for a price table |
| L1 | Command count by version | `sum by (service_version) (count_over_time({service_name="example"} \| com_example_command_name != "" [2h]))` | verified, equals Q01 |
| L2 | Error count by `error.type` | `sum by (error_type) (count_over_time({service_name="example"} \| com_example_command_name != "" \| error_type != "" [2h]))` | verified |
| L2b | Error rate, ratio of two metric queries | the L2 sum `/ on () group_left` the sum of `count_over_time` without the error filter | verified; `scalar()` is a parse error |
| L3 | Exact p95 per command | `quantile_over_time(0.95, {service_name="example"} \| com_example_command_name != "" \| unwrap com_example_command_duration \| __error__="" [2h]) by (com_example_command_name)` | verified, equals Q03 |
| L9 | CI provider split | `sum by (com_example_ci_provider) (count_over_time({service_name="example"} \| com_example_command_name != "" [2h]))` | verified |
| L10 | Received records per run id (the received side of Q10) | `sum by (cicd_pipeline_run_id) (count_over_time({service_name="example"} \| com_example_command_name != "" \| cicd_pipeline_run_id != "" [2h]))` | verified |
| T1 | Failed step spans | `{ span.com.example.ci.step = true && status = error }` | verified; counts doubled by a replay |
| T2 | Steps slower than 150 s | `{ span.com.example.ci.step = true && duration > 150s }` | verified |
| T3 | Attempt-2 pipeline roots | `{ name = "RUN ci" && span.com.example.ci.run.attempt = 2 }` | verified |
| T4 | Cache misses over 5 s | `{ span.bazel.cache.hit = false && duration > 5s }` | verified |
| T5 to T7 | p50 by revision, p50 by cache hit, step error rate (TraceQL metrics) | `{ ... } \| quantile_over_time(duration, .5) by (...)` | UNVERIFIED (2026-12-04): HTTP 500 `end must be greater than start` |

## No-Backend Report

A team without a backend gets one static HTML report from the recipes, with no Python module. `duckdb -html` prints table rows with their own header row; wrap each recipe in its own table. The rows come from the same views and recipes that carry goldens, so the report cannot drift from them. `$DATA` is a directory of Collector JSONL (the fixture from the block above, or the real exporter output).

```sh
for q in q01-count-by-version q02-error-rate q03-duration-percentiles; do
  echo "<h2>$q</h2><table border=\"1\">"
  "$DUCKDB" -html -init /dev/null -cmd "SET VARIABLE data_dir='$DATA';" -cmd ".read $QUERY_DIR/views-json.sql" -c ".read $QUERY_DIR/$q.sql"
  echo '</table>'
done > report.html
```

## What Agents Get Wrong Here

1. **Auto-detecting OTLP JSON** and a dotted path without `$.`: the first fails on the next file, the second returns NULL and empties a view without an error (TEL-QRY-02, TEL-QRY-03).
2. **Counting before deduplicating**, and grouping reruns by trace id, so spans double and flake reads zero (TEL-QRY-05, TEL-QRY-06).
3. **A bare instant selector or `increase` on short-process metrics**, and a `target_info` join on `job` (TEL-QRY-08, TEL-QRY-09).
4. **Selecting LogQL events by event name**, or `scalar()` for a ratio (TEL-QRY-10).
5. **Stale syntax from training data**: `x -> ...` lambdas, `duration` as a `read_otlp_traces` column, the `otlphttp` Collector alias (TEL-QRY-11 catches them on the golden run).
6. **A percentile with no provenance**: a bucket p95 read as exact, or a p95 over three samples (TEL-QRY-07).
7. **A recipe with no golden**, or a golden edited by hand to make a diff go away (TEL-QRY-11).
8. **Running the `otlp` extension on a 126 MB file** and reading "file too large" as a data problem (TEL-QRY-04).
