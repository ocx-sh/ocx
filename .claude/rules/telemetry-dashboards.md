---
paths:
  - "**/dashboards/**/*.json"
  - "**/*dashboard*.py"
  - "**/*dashboard*.json"
  - "**/*.rules.yml"
  - "**/*.rules.yaml"
  - "**/alerting/**/*.yml"
  - "**/alerting/**/*.yaml"
  - "**/*.sloth.yml"
  - "**/*.sloth.yaml"
  - "**/telemetry*/queries/**/*.sql"
  - "**/*.promql"
  - "**/*.logql"
  - "**/*.traceql"
  - "**/pint.hcl"
  - "**/.pint.hcl"
summary: The telemetry analysis index for dashboards as code, Prometheus alert and recording rules, Sloth SLOs and queries over exported telemetry - the gate, the non-negotiables, and the dashboards, alerts and queries depth
keywords: dashboards,grafana,dashboards-as-code,prometheus,promql,alerting,burn-rate,slo,sloth,pint,promtool,duckdb,sql,logql,traceql,histogram-quantile,otlp-json,telemetry
license: Apache-2.0
repository: https://github.com/ocx-sh/grimoire-lore
metadata:
  grim.requires.skills.telemetry-dashboards-reference: "./telemetry-dashboards-reference:0"
  grim.requires.skills.telemetry-quality-reference: "./telemetry-quality-reference:0"
---

# Telemetry Dashboards

Traps, not a monitoring course. Every line names a mistake generated analysis code makes by default: a quantile averaged across routes, a ratio in `short`, a burn alert with `for: 5m`, `time() - gauge` on a pushed metric, `read_json_auto` over Collector files, a dashboard Grafana accepted and no panel could query. Scope is the files that read telemetry: dashboard JSON and its generator, Prometheus rule and Sloth files, SQL recipes and PromQL, LogQL and TraceQL files. What to measure is `telemetry-quality`. This rule loads by layout, so keep dashboards in `dashboards/`, rules in `alerting/` or `*.rules.yml`, dashboard JSON or generator files with `dashboard` in the name, and SQL recipes under a `telemetry*` directory (`telemetry*/queries/`); an adopter overrides the layout once, in the globs. It never loads on Markdown.

Contents: [The Gate](#the-gate) · [Non-Negotiables](#non-negotiables) ·
[Where the Depth Is](#where-the-depth-is) · [Severity](#severity) · [Siblings](#siblings)

## The Gate

Run it after every change to a dashboard spec, a rule file or a recipe. The scripts are in the `telemetry-dashboards-reference` skill. `DASH_DIR` holds the rendered dashboards, `RULES_DIR` the rule files, `QUERY_DIR` the recipes, `DUCKDB` the pinned binary as one path (resolve it with `command -v duckdb` inside the pinned toolchain). Each tool needs a `command -v` preflight; a missing tool is listed under `did not run:`, never skipped.

```sh
CHECKS=.claude/skills/telemetry-dashboards-reference/checks
python3 -I "$CHECKS"/dashboard_lint.py "$DASH_DIR"                                 # 1 units, questions, $ds, quantile shape, signal name (TEL-DASH-02 to 04, 18); files or directories
python3 -I "$CHECKS"/burn_lint.py "$RULES_DIR"                                     # 2 burn windows, volume guard, severity, annotations (TEL-DASH-08, 09, 11); files or directories
promtool check rules --lint=all --lint-fatal "$RULES_FILE"                         # 3 per rule file (TEL-DASH-12)
pint --offline --config "$CHECKS"/pint.hcl lint "$RULES_DIR"                       # 4 policy, plus once on the seeded fixture, which must fail (TEL-DASH-12)
promtool test rules "$RULES_DIR"/tests.yml                                         # 5 low traffic and early-ending series (TEL-DASH-10, 13)
python3 -I "$CHECKS"/run_recipes.py --duckdb "$DUCKDB" "$QUERY_DIR"                # 6 recipes against golden output (TEL-QRY-11)
python3 -I "$CHECKS"/verify_dashboards.py --url "$GRAFANA_URL" "$DASH_DIR"          # 7 when a throwaway Grafana is up (TEL-DASH-06)
```

**Pinned** tool versions, re-checked 2026-12-04: Grafana 13.3.2, Prometheus and promtool 3.16.0, pint v0.90.0, Sloth v0.16.0, DuckDB 1.5.6, the version that produced the shipped goldens. An adopter on another DuckDB regenerates the goldens once and records the version in each golden header, as a deliberate re-pin (`queries.md`). promtool, pint and Sloth were in no package index that could pin them as of 2026-12-04, so steps 3 to 5 and the Sloth regenerate usually print `did not run:` on a fresh host. The shipped rule files were checked by step 2 only, not by promtool or pint (`alerts.md`, Dates and Versions). Step 4 also runs on `checks/fixtures/alerts/neg2.rules.yml` and must exit non-zero: a policy that cannot fail checks nothing. A passing step 1 or 2 is a lint of shape, never proof that a query returns data: that is step 7.

If the `dash_files` canary (`dashboards.md`, Source Lists) fires, run `git ls-files -z -- '*.json' | xargs -0 -r grep -l '"panels"'` and report the count under `ran:`: a nonzero count is a dashboard outside the layout, to lint by path, never a pass.

List every step under `ran:` or `did not run:` with the reason. A change is done when the report names each command, its exit status and the tool versions. Narration is not evidence.

## Non-Negotiables

Every line below blocks a merge within the scope it names. IDs resolve through [Where the Depth Is](#where-the-depth-is), where each rule carries its rationale and verification.

| # | Rule | ID |
|---|---|---|
| 1 | Ship dashboards as Classic JSON rendered from a committed data spec. Never hand-edit the JSON, and never author in Jsonnet or grafonnet. | TEL-DASH-01 |
| 2 | Make the data source a `$ds` variable. Never write a data source uid or leave an exported `DS_` input. | TEL-DASH-02 |
| 3 | Give every panel a unit (`percentunit` for a ratio) and a description that is the one question it answers. | TEL-DASH-03 |
| 4 | Take quantiles only as `histogram_quantile(q, sum by (le, ...) (rate(...)))`. Never average or sum quantiles. | TEL-DASH-04 |
| 5 | A burn-rate alert joins a long and a short window with `and` and sets no `for:`. | TEL-DASH-08 |
| 6 | Read last-success staleness through `last_over_time(...[7d])`, never on the raw gauge. | TEL-DASH-10 |
| 7 | Pass promtool and pint with the policy config, and prove pint on the seeded negative, which must fail. | TEL-DASH-12 |
| 8 | Read Collector JSON with an explicit schema and `$.` paths. Dedup spans on `(trace_id, span_id)` and group reruns by run id. | TEL-QRY-02, TEL-QRY-03, TEL-QRY-05, TEL-QRY-06 |
| 9 | Never use a bare instant selector on a metric from a short-lived process. Promote `service.version` and the environment instead of joining `target_info`. | TEL-QRY-08, TEL-QRY-09 |
| 10 | Ship a recipe only with its fixture, command, engine version and golden output. Use the DuckDB `otlp` extension only on files under 100 MB. Use a Foundation SDK only pinned. | TEL-QRY-11, TEL-QRY-04, TEL-DASH-07 |

## Where the Depth Is

Read the file for the work you are about to do. One level deep. Depth files ship in the `telemetry-dashboards-reference` skill this rule requires; load it, or read `.claude/skills/telemetry-dashboards-reference/<file>` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/` when installed globally).

| Doing… | Read |
|---|---|
| Writing or changing a dashboard spec, rendering dashboards, choosing a delivery route, or verifying panels against a live Grafana (TEL-DASH-01 to 04, 06, 07, 15, 17 to 19) | [telemetry-dashboards-reference/dashboards.md](../skills/telemetry-dashboards-reference/dashboards.md) |
| Writing an alert or recording rule, a burn rate, a staleness alert, a runbook annotation, a rule test, or a Sloth SLO (TEL-DASH-08 to 14, 16, 20) | [telemetry-dashboards-reference/alerts.md](../skills/telemetry-dashboards-reference/alerts.md) |
| Querying exported telemetry: a DuckDB view, a recipe, PromQL on short-lived processes, LogQL, TraceQL, the storage ladder (TEL-QRY-01 to 11) | [telemetry-dashboards-reference/queries.md](../skills/telemetry-dashboards-reference/queries.md) |
| Editing the spec or the generator, or adding a dashboard or a panel | `generator/dashboard_specs.py` and `generator/dashboard_emit.py` in the same skill, read through `dashboards.md` |
| Adding or changing a recipe or its fixture | `queries/` in the same skill, read through `queries.md` |
| Choosing metrics, instruments, buckets or a metric-set row before a panel needs them (TEL-MET) | [telemetry-quality-reference/metrics.md](../skills/telemetry-quality-reference/metrics.md) and [metric-sets.md](../skills/telemetry-quality-reference/metric-sets.md) |
| A guided pass through metrics, queries, dashboards and alerts for one tool | `telemetry-analyze` (skill) |
| Writing the instrumentation, the Collector config or the consent logic behind the data | `telemetry-quality` (sibling rule) |

## Severity

MUST = Block: fix before it lands. SHOULD = Warn: fix, or state why not in the commit body. CONSIDER = Suggest: never blocks, never re-raised after a decline.

Rules marked **pinned** encode an agreed decision rather than a derivable fact: the starting thresholds, the 24 h default range and the burn multipliers of the shipped dashboards and rules, the `rate-interval` lint row, and the `telemetry*/queries/` layout. Each is a default an adopter overrides once, in the spec or the rule file, never per panel. As of 2026-12-04 the nine dashboards passed `verify_dashboards.py` on Grafana 13.2.2 (not the 13.3.2 pin) against synthetic series, and the shipped rule files ran through `burn_lint.py` only. Not studied here: Perses beyond a REST load, Grafana Cloud, Mimir and Thanos rule evaluation, and Windows or macOS.

## Siblings

- **`telemetry-quality`**: co-loads on its own paths. It owns names, units and cardinality (TEL-SIG-03, TEL-SIG-04, TEL-MET) and the pipeline that feeds the series. This set owns how the series are shown, alerted on and queried.
- **`marketing-measurement`**: public usage and adoption claims. A dashboard of an opted-in cohort never backs one (TEL-MET-10).
- **`telemetry-analyze`, `telemetry-review`**: the procedure and the review over these rule IDs. They cite them and never restate them.
