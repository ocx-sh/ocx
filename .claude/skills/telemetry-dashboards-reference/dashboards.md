---
title: Dashboards as Code
summary: The TEL-DASH rows for dashboards, owning the delivery route, the nine shipped dashboards, the spec and generator, the offline lint, live verification before merge and the Foundation SDK pin
---

# Dashboards as Code

Owns how a dashboard is delivered and checked: Classic JSON rendered from a committed data spec, the data source variable, units and questions, quantile shape, a live run of every panel query, and the pinned SDK. Alert and recording rules, burn rates and SLO specs are the TEL-DASH rows 08 to 14 in `alerts.md`. Which metrics exist and their names are TEL-MET and TEL-SIG rows in the `telemetry-quality-reference` skill (`metrics.md`, `metric-sets.md`). Reading exported telemetry with SQL is the TEL-QRY rows in `queries.md`.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Delivery Route](#delivery-route) · [The Nine Dashboards](#the-nine-dashboards) ·
[Generator](#generator) · [Rows](#rows) · [Live Verification](#live-verification) ·
[What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. Re-check a row when Grafana ships a minor release, or after 6 months.

| Fact | Value (as of 2026-12) | Source and source date | Rows |
|---|---|---|---|
| Grafana API versions | Measured on 13.3.1: the server answered `v2`, `v2beta1`, `v2alpha1`, `v1`, `v1beta1`, `v0alpha1`. UI Import refused v2 with HTTP 400. The v2 API returned 201 for a dangling element reference, an unknown plugin and an unknown unit. Classic JSON was the only form every ingress accepted | [JSON model](https://grafana.com/docs/grafana/latest/dashboards/build-dashboards/view-dashboard-json-model/), measured 2026-12-04 | 01, 06 |
| Classic `schemaVersion` | The generator writes 41 and 13.3.1 accepted it. This is measured, not documented: the docs show 42 in the v1 resource example. Re-check the exported value on 13.3.2 | same page, measured 2026-12-04 | 01 |
| Grafana 13.0.0 | A migration bug may lose dashboards and folders. Start from 13.3 or later | [what's new in 13.0](https://grafana.com/docs/grafana/latest/whatsnew/whats-new-in-v13-0/), 2026 | 01 |
| Dashboards as code | Grafonnet is "not officially supported"; Grizzly was removed | [as-code](https://grafana.com/docs/grafana/latest/as-code/), fetched 2026-12-04 | 01 |
| Grafana Foundation SDK | `0.0.22` (2026-10-29), "public preview". An unpinned `pip install` resolves to the epoch-versioned `10.1.0` builds, which have no v2 builders | [PyPI](https://pypi.org/pypi/grafana-foundation-sdk/json), 2026-10-29 | 07 |
| Perses | 0.55.1 (2026-11-02). REST load of 43 of 43 panels worked; `percli lint --plugin.path` caught a bad unit; the CUE and Go as-code build was not run | [Perses releases](https://github.com/perses/perses/releases), 2026-11-02 | route table |
| Latest releases at read date | Grafana 13.3.2 (2026-11-24), Prometheus 3.16.0 (2026-11-05), otel-lgtm 0.41.2 (2026-11-27) | GitHub release APIs, 2026-12-04 | all |
| The nine dashboards were last run against a live Grafana | Measured 2026-12-04: `verify_dashboards.py` printed `ok 85 not-ok 0` on Grafana 13.2.2 (the older pin, not the 13.3.2 of Tool pins) fed by Prometheus 3.14.0 with `promote_resource_attributes: [service.version, deployment.environment.name]`, the `fixtures/gen_otlp.py` series (`gen_otlp.py 120 0`, history only) and the Sloth stub rules. The `desktop`, `tests` and `library` boards read synthetic series only: no real app, test run or host application has emitted them (UNVERIFIED, 2026-12-04). Without the promotion setting every `$env` and `$version` variable returned no values | none | 06 |
| Panel thresholds, default range (24 h) and refresh (1 m) | **Pinned** starting points from a synthetic rig. The owner sets production values. An adopter overrides once, in the spec | none | 01 |

## Source Lists

A grep over a list that is empty prints nothing, which reads as a pass. Define the lists once, run the canary, then run the blocks. Run from the repository root.

```sh
CHECKS=.claude/skills/telemetry-dashboards-reference/checks
GEN=.claude/skills/telemetry-dashboards-reference/generator
dash_files() { git ls-files -z --cached --others --exclude-standard -- ':(glob)**/dashboards/**/*.json' ':(glob)**/*dashboard*.json' ':(exclude,glob)**/fixtures/**' "$@"; }
# canary: any output means the list is empty
dash_files | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: dash_files lists nothing" }'
# when the list is empty, count Grafana-shaped JSON anywhere: a nonzero count is a layout miss, not a pass
git ls-files -z -- '*.json' | xargs -0 -r grep -l '"panels"' | wc -l
```

## Delivery Route

| Route | When | Verified | Decision |
|---|---|---|---|
| Data spec and generator to Classic JSON | default | `dashboard_specs.py` and `dashboard_emit.py` render nine dashboards. Classic loaded through UI Import, the resource API and file provisioning | **ship** (TEL-DASH-01) |
| Grafana Foundation SDK | the team already codes in Go, TypeScript or Python | a Python 0.0.22 demo built a v2 dashboard, 2 of 2 panels ran | allowed, pinned (TEL-DASH-07) |
| Perses (`percli`, CUE or Go as code) | a Prometheus-only shop that wants server-side validation and a small footprint | REST load 43 of 43, lint caught a bad unit, as-code build not run | alternative render: `dashboard_emit.py --perses` |
| Static DuckDB HTML report | no backend at all | 20,900 rows, 4 queries, one HTML file; cannot alert | the no-backend route, in `queries.md` |
| Grafonnet, Jsonnet, hand-written JSON, Grizzly | never | n/a | rejected |

## The Nine Dashboards

All nine: a `$ds` data source variable, tags `telemetry` plus the use case, default range 24 h, refresh 1 m, and one unit and one question on every panel. Names follow the vocabulary of `metric-sets.md`: the owned prefix is `example` in the shipped render (`--namespace` changes it), the version comes from the promoted `service.version` label, and an error is `error.type` present, never an outcome label. There is no OS, caller or attempt split: those come from records (TEL-SIG-03, TEL-SIG-04).

| Dashboard (uid) | Variables | Panels (unit, kind) | Metric-set rows |
|---|---|---|---|
| CLI usage (`tel-cli-usage`) | `$env`, `$command`, `$version` | Invocations in range (short, stat); Error ratio (percentunit, stat, 5 and 10 percent); Slow-run share over 1 s (percentunit, stat); Version share (percentunit, bar gauge); Invocations per minute by command (opm); Error ratio by command; Latency p95 by command (s); Latency heatmap | CLI-1, CLI-8 |
| CI pipeline health (`tel-ci-pipeline`) | `$env`, `$pipeline` | Success ratio (red under 90 percent, green from 95); Runs in range; Active runs; Seconds since last success (s, bar gauge); Runs per hour by result; Failed-run ratio by pipeline; Successful-run p50 and p90 (s); Errors by type | CI-1, CI-6, CI-7, CI-9 |
| Build performance (`tel-build`) | `$env`, `$tool` | Cache hit ratio by tool (red under 50 percent, green from 70); Build time by tool (s); Builds in range; Warm p90 by tool; Cold p90 by tool; Cache requests by result (reqps); Duration heatmap | BLD-1, BLD-3 |
| Service RED (`tel-service-red`) | `$env`, `$route` | Request rate (reqps); 5xx ratio (1 and 5 percent); p50, p95, p99 (s); p95 by route; Requests in flight; Latency heatmap; Error ratio by SLO; Current burn rate by SLO (`slo:*` series) | SVC-1, SVC-2, SVC-8 |
| AI agent (`tel-agent`) | `$env`, `$agent` | Runs per minute (opm); Error ratio; Run duration p50 and p95 (s); Tokens per second by type; Tokens per run; Tool-call error ratio; Tool-call p95 (s). The description names `semantic-conventions-genai v0.1.0` (TEL-MET-09) | AGT-2, AGT-4, AGT-6 |
| Batch jobs (`tel-batch`) | `$env`, `$job` | Seconds since last success (s, bar gauge); Last-success age over time; Run duration p90 by job; Items by result; Item failure ratio by job. The age is `time() - max by (job) (last_over_time(<ns>_job_last_success_timestamp_seconds[7d]))` (TEL-DASH-10), the panel behind the staleness alert in `alerts.md` | BAT-1, BAT-2, BAT-3 |
| Desktop app and editor extension (`tel-desktop`) | `$env`, `$version` | Crash-free sessions (percentunit, stat, red under 99 percent, green from 99.5); Sessions in range; Startup p95 by start type (s); Sessions per hour by outcome; Jank-frame share by screen (percentunit); Feature share of uses (percentunit, bar gauge); Operation p95 by operation (s); Operation error ratio by operation. Every title or description names the opted-in cohort | DSK-1 to DSK-5 |
| Test runs (`tel-tests`) | `$env`, `$suite` | First-attempt pass ratio (red under 95 percent, green from 99); First-attempt cases; Flaky share (stat, 1 and 3 percent); Suite runs by status (bar gauge); First-attempt pass ratio by suite; Flaky share by suite; Suite duration p90 by suite (s); Cases per hour by result and attempt | TST-1, TST-2 |
| Library as seen by its host (`tel-library`) | `$env`, `$host`, `$operation` | Operations per minute by operation (opm); Operation error ratio; Operation p95 (s); Retries per operation call; HTTP client p95 by server (s); HTTP client error ratio by server | LIB-1 to LIB-3 |

The last three boards cover the use cases the index in `metric-sets.md` routes to them. `tel-desktop` reads only installations that opted in: every ratio is that cohort, and the titles and the description say so. `tel-tests` takes its flaky share from retry-cured cases over first-attempt cases, a lower bound; a per-case flake list stays a query over spans (Q05, Q07 in `queries.md`). `tel-library` is a board to copy into the host's own dashboard: the library's metric prefix is the `--namespace` value, the `$host` variable reads the host's `job`, and the two HTTP panels chart the host's `http.client.request.duration` without duplicating it. A use case with no board here has no shipped view; write its metric-set row first.

The service dashboard assumes Sloth generated the `slo:*` rules from `slo/example-api.sloth.yml` with `sloth_service` equal to `example-api`. Do not panel `slo:period_error_budget_remaining:ratio` until the SLO period has full history (TEL-DASH-14).

## Generator

`generator/dashboard_specs.py` is the one file an adopter edits: one function per dashboard returning panels as data. `generator/dashboard_emit.py` renders it. `dashboard_emit.py` puts its own directory first on `sys.path`, so both invocations below work.

```sh
python3 -I "$GEN"/dashboard_emit.py --namespace example --out "$DASH_DIR"   # render Classic JSON
python3 -I "$GEN"/dashboard_emit.py --check --out "$DASH_DIR"               # exit 1 when a committed render differs
python3 -I "$GEN"/dashboard_emit.py --perses --prom-url "$PROM_URL"         # Perses form, into dashboards-perses
```

`--namespace` is the Prometheus form of the owned prefix: the OTel metric `example.command.duration` is `example_command_duration_seconds`. The generator writes Classic only. A v2 resource render is not shipped, because the v2 API accepted broken dashboards on 13.3.1 (Dates and Versions). Panel queries use `$__rate_interval` for every rate and `$__range` only in instant stat and bar gauge panels. `dashboard_lint.py` reports a fixed window under the finding name `rate-interval`. The window is standard Grafana practice, so it carries no TEL-DASH ID: TEL-DASH-05 is retired and its number is not reused.

## Rows

Block `TEL-DASH-NN` follows the table that cites it. `DASH_DIR` is the directory of rendered dashboards. A lint or grep that prints nothing passes.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-DASH-01 | Ship dashboards as Classic JSON rendered from a committed data spec by a generator (Grafana 13.x). Set `schemaVersion` to the value the pinned Grafana writes on export; the shipped generator writes 41. Emit a v2 resource only as a second render, for teams on the resource APIs or Git Sync. Never hand-edit the JSON. Never author in Jsonnet or grafonnet. | Classic was the only format all three ingresses accepted on 13.3.1. Hand-edited JSON churns `id`, `version` and `gridPos`. Grafonnet is "not officially supported". | See block TEL-DASH-01: the render check exits 0, and the two lists print nothing. | MUST |
| TEL-DASH-02 | Make the data source a dashboard variable (`$ds`) and reference it from every panel and query. A dashboard with a second data source type adds a second datasource variable (for example `$ds_logs`); the lint accepts any variable of type `datasource`. Never write a data source uid and never leave an exported `DS_` input. | The same file then loads in any Grafana. Exports carry `__inputs` and hard-coded uids. | See block TEL-DASH-02: `dashboard_lint.py` prints nothing and the input grep prints nothing. | MUST |
| TEL-DASH-03 | Give every panel a unit (`percentunit` for a ratio, `s` for a duration) and a `description` that states the one question the panel answers. A ratio under any other unit is wrong. A unit set only in `fieldConfig.overrides` is not a default unit. | A unitless ratio reads `0.043` for 4.3 percent. A panel with no question has no owner and rots. | See block TEL-DASH-03: `dashboard_lint.py`. Review: each description is one question and ends with `?`, and says which statistic the panel shows. A division of two different quantities (bytes per request) reads as a ratio: give it a `suffix:` unit. The ratio test is UNVERIFIED (2026-12-04) beyond the shipped boards and a handful of community shapes. | MUST |
| TEL-DASH-04 | Take quantiles only as `histogram_quantile(q, sum by (le, ...) (rate(x_bucket[...])))`. Never average, sum or take the max of quantiles. A recording-rule name (`job:x_bucket:rate5m`) is accepted as the argument; read the rule file to confirm it groups by `le`. | Without `le` the quantile is undefined, and an aggregate over quantiles is meaningless. Copied single-series examples drop `sum by (le)`. | See block TEL-DASH-04: the lint and the aggregate grep print nothing. | MUST |
| TEL-DASH-06 | Before merge, load every dashboard into a throwaway Grafana fed by the fixture generator, and run every panel and variable query through `POST /api/ds/query`. Fail on any empty or error result. | Grafana v2 accepted a dangling reference, an unknown plugin and an unknown unit with HTTP 201. A panel can be well formed and return nothing. | See block TEL-DASH-06: needs a live Grafana; prints `ok N not-ok 0` with N equal to the panel plus variable count. | SHOULD |
| TEL-DASH-07 | If the Grafana Foundation SDK is used, pin it exactly (`grafana-foundation-sdk==0.0.22` as of 2026-12) and set the data source variable on every query. | An unpinned install resolved to the epoch-versioned Grafana 10.1.0 bindings. The SDK's `QueryV2` emitted no data source reference. | See block TEL-DASH-07: prints nothing. | MUST |
| TEL-DASH-15 | A panel title or legend that names a statistic must match its query. `avg`, `average` and `mean` need `avg(...)`, `avg_over_time` or `_sum` divided by `_count`. `pNN`, `quantileNN` and `median` need `histogram_quantile` at that quantile. A panel that runs several quantiles names each one in its legend. | The OpenTelemetry demo dashboards title `histogram_quantile(0.50, ...)` "Average Duration", and run quantiles 0.50, 0.95, 0.99 and 0.999 under one "quantile95" title with the 0.50 series labelled by service only. Readers take the median for p95. TEL-DASH-03 passes both. | See block TEL-DASH-15: the lint prints nothing. Review: a statistic the lint cannot parse (wording such as "typical", a recorded `slo:` series) is read by hand. | MUST |
| TEL-DASH-17 | Never end a ratio, success-percentage or quantile query in `or vector(0)` or `or on() vector(0)`. The fallback is allowed on counts and rates only. The same holds for a numeric panel fallback: `fieldConfig.defaults.noValue` of `0` or `0%` on such a panel, and an OpenObserve `error_config.default_data_on_error` that holds a value. | The fallback turns no data into 0. A Collector that is down or idle then shows 0 percent success, which reads as total failure, not as missing data. It also binds to the whole expression, so `... * 100 or vector(0)` adds a label-less series next to the per-label ones. | See block TEL-DASH-17: the lint and the grep print nothing. Review: a count that needs a zero line keeps `or vector(0)`. The lint reads `noValue` but skips OpenObserve files, so read `default_data_on_error` there by hand. | MUST |
| TEL-DASH-18 | A panel title or legend that names a success signal (ingest, accepted, sent, success, export) must not chart a failure counter (refused, failed, error, dropped, rejected), and a title that names a failure must not chart a success counter. A panel that charts a failure counter says so in its title. | The Jaeger monitoring mixin titles `otelcol_receiver_refused_spans_total` "Span Ingest Rate" and `otelcol_exporter_send_failed_spans_total` "Span Export Rate". Both read as throughput and chart refusals and failures. TEL-DASH-03 and TEL-DASH-15 pass both. | See block TEL-DASH-18: the lint prints nothing. Review: a division is skipped as a ratio over a total, so read those by hand. The word lists are UNVERIFIED (2026-12-04) beyond the seeded fixture and the nine shipped dashboards. | SHOULD |
| TEL-DASH-19 | Every board the Index of `metric-sets.md` names for a use case is a rendered file in the shipped `dashboards/` directory, and every rendered file there is named in the Index. A use case with a metric table and no board says so in the Index, with the reason. | A use case routed to "none shipped" or "not designed" gets no view, and a board that no Index row names is never found. The desktop, test-run and library tables stayed boardless for that reason until the Index was read against the directory. | See block TEL-DASH-19: prints nothing. Review: a board's panels still cover the metric-set rows its Index row lists. | SHOULD |

```sh
# TEL-DASH-01 (a): the committed render equals the spec. Exits 0
python3 -I "$GEN"/dashboard_emit.py --check --out "$DASH_DIR"
# TEL-DASH-01 (b): Jsonnet sources. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.jsonnet' ':(glob)**/*.libsonnet'
# TEL-DASH-01 (c): a render without the pinned schemaVersion. Prints nothing
dash_files | xargs -0 -r grep -L -F -e '"schemaVersion": 41' --
# TEL-DASH-02: offline lint (files or directories), then exported inputs. Both print nothing
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"
dash_files | xargs -0 -r grep -n -H -F -e '${DS_' -e '__inputs' --
# TEL-DASH-03: the lint covers unit, description and percentunit on a ratio. Prints nothing
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"
# TEL-DASH-04: an aggregate over histogram_quantile, then the lint. Both print nothing
dash_files | xargs -0 -r grep -n -H -E -e '(avg|sum|min|max|quantile)(_over_time)?( +(by|without) *\([^)]*\))? *\( *([0-9.]+ *, *)?histogram_quantile' --
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"
# TEL-DASH-15: a title or legend whose statistic its query does not compute. Prints nothing
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"
# TEL-DASH-17: vector(0) on a division or a quantile (the lint also reads the panel unit). Both print nothing
dash_files | xargs -0 -r grep -n -H -E -e '"expr".*(\)[[:space:]]*/|histogram_quantile).*vector\(0\)' --
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"
# TEL-DASH-18: a title or legend naming a success signal over a failure counter, or the reverse. Prints nothing
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"
# TEL-DASH-19: Index board names against the shipped render files; a name in one only is the finding. Prints nothing
DREF=.claude/skills/telemetry-dashboards-reference; QREF=.claude/skills/telemetry-quality-reference
{ awk -F'|' '/^## Index/ { f = 1; next } /^## / { f = 0 } f && NF >= 5 && match($4, /`[^`\/]+`/) { print "index " substr($4, RSTART + 1, RLENGTH - 2) }' "$QREF"/metric-sets.md
  for f in "$DREF"/dashboards/*.json; do echo "file $(basename "$f" .json)"; done; } | sort -k2 | uniq -f1 -u
# TEL-DASH-06: all panel and variable queries against a live Grafana (see Live Verification)
python3 -I "$CHECKS"/verify_dashboards.py --url "$GRAFANA_URL" "$DASH_DIR"
# TEL-DASH-07: a Foundation SDK line that is not an exact pin. Prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*requirements*.txt' ':(glob)**/pyproject.toml' ':(glob)**/package.json' ':(glob)**/go.mod' | xargs -0 -r grep -n -H -F -e grafana-foundation-sdk -- | grep -v -E -e '==|"[0-9]| v[0-9]'
```

`dashboard_lint.py` reads Classic JSON, the v1 resource wrapper and the v2 form. It reports TEL-DASH-02 (no `ds` variable, a hard-coded data source), TEL-DASH-03 (no unit, no question, a ratio, including a bare `a / b`, whose unit is anything but `percentunit` (or `percent` with a factor of 100, or a `suffix:` unit; a `_sum` over `_count` mean is exempt), a `_milliseconds_` metric under unit `s` without `/ 1000`; a table takes its unit from a column override, and nodeGraph, logs, alertlist, news, dashlist and traces panels need none), TEL-DASH-18 (a title or legend names a success signal over a failure counter or the reverse), TEL-DASH-15 (a title or legend names a mean, a pNN, quantileNN or median that no query computes; with more than one quantile in a panel, a legend that does not name its own), TEL-DASH-04 (an aggregate over a quantile, a `histogram_quantile` argument that is not `sum` grouped by `le`, `sum without (le)` included) and TEL-DASH-17 (`vector(0)` in a query of a percent or percentunit panel, of a division, or of a quantile; a numeric `noValue` on such a panel) and `rate-interval` (a fixed window; a stat panel that also holds `$__range` is exempt). It prints one line per panel and problem with the panel id and grid position, skips a Perses file and an OpenObserve file (top-level `tabs`, or panels with `queries` and no `targets`) with a note, and reports any other non-dashboard JSON as `not a dashboard JSON`. `python3 -I "$CHECKS"/dashboard_lint.py --self-test` proves it over `checks/fixtures/dashboards/`.

## Live Verification

Run once per change to a spec, never in a pull request check that has no Grafana. The fixture generator feeds a throwaway Prometheus through its OTLP endpoint. Two `service-red` panels read Sloth series (`slo:*`) that the generator does not send: list `checks/fixtures/slo-stub.rules.yml` under `rule_files` of that Prometheus so they return data. Without it the expected result is `ok 83 not-ok 2`, and that run fails. Use ports above 30000 and never a Prometheus that already holds foreign series.

```sh
python3 -I "$CHECKS"/fixtures/gen_otlp.py 120 10 "$OTLP_ENDPOINT"                       # 120 minutes of history, then 10 live
python3 -I "$CHECKS"/verify_dashboards.py --url "$GRAFANA_URL" --datasource-uid "$PROM_UID" "$DASH_DIR"
```

The script imports each dashboard, reads it back, substitutes `$__rate_interval`, `$__range` and the template variables, and runs every query. It prints each not-ok item and then `ok N not-ok M`. It exits non-zero when M is above 0, when N is 0, and when N differs from the panel plus query-variable count of the files (85 for the nine shipped dashboards). `--api resource` imports through the v1 resource API and retries a 409 with a PUT that carries the stored `resourceVersion`. Staleness and absence alerts need 24 hours of history before they mean anything on a fresh Prometheus (`alerts.md`).

## What Agents Get Wrong Here

1. **Hand-editing a render.** Fixing a panel in the JSON, or exporting from the UI and committing the export, instead of editing the spec and re-rendering (TEL-DASH-01, TEL-DASH-02).
2. **Copying a single-series quantile.** `histogram_quantile(0.95, rate(x_bucket[5m]))`, or averaging p95 across routes, or a fixed `[5m]` where `$__rate_interval` belongs (TEL-DASH-04).
3. **A unit that looks fine.** A ratio in `short` reads `0.043`; a question-less panel nobody owns (TEL-DASH-03).
4. **Reading "imported" as "works".** A dashboard that Grafana accepts with HTTP 200 or 201 and whose panels return nothing, because a metric name drifted from the instrument (TEL-DASH-06).
5. **Old vocabulary.** `cli.invocation.duration`, an outcome label, an OS or caller label, an attempt dimension, a `gen_ai.client.token.usage` metric. The names in `metric-sets.md` are the ones (TEL-SIG-03, TEL-SIG-04, TEL-MET-09).
6. **A title that names the wrong statistic.** "Average" over a median, or one "p95" title over four quantiles with unlabelled series (TEL-DASH-15).
7. **An unpinned Foundation SDK or a Jsonnet reach.** Both resolve to something that does not match the docs (TEL-DASH-07, TEL-DASH-01).
8. **Zero-filling a ratio.** `... * 100 or vector(0)` on a success-rate panel shows 0 percent when the source is down (TEL-DASH-17).
