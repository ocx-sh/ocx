---
name: telemetry-dashboards-reference
description: Dashboard generator, alert rules, SLO spec, query recipes and lint scripts behind the telemetry-dashboards rule, loaded on demand. Use when the telemetry-dashboards rule routes you here, when a task cites a TEL-DASH or TEL-QRY rule ID, or when you need the shipped dashboard spec, recording and alert rules, DuckDB recipes or their fixture. Not for what to measure, which is the metrics files of telemetry-quality-reference.
license: Apache-2.0
metadata:
  keywords: dashboards,grafana,dashboards-as-code,prometheus,alerting,burn-rate,slo,sloth,pint,promtool,duckdb,sql,otlp-json,telemetry,reference
  summary: Dashboard generator, alert rules, SLO spec, query recipes and lint scripts behind the telemetry-dashboards rule
user-invocable: false
---

# telemetry-dashboards-reference

Depth for the `telemetry-dashboards` rule, installed with it. The rule index says which file fits the task. Read that one file; do not read the set. What to measure (metric tables, names, buckets, cardinality) is the `metrics.md` and `metric-sets.md` of the `telemetry-quality-reference` skill, which the rule also requires.

| File | Holds |
|---|---|
| [dashboards.md](dashboards.md) | Delivery route, the nine dashboards, the spec and generator, live verification, the Foundation SDK pin (TEL-DASH-01 to 04, 06, 07, 15, 17 to 19; 05 is retired) |
| [alerts.md](alerts.md) | Burn-rate rules, volume guards, staleness, severities and annotations, promtool and pint, rule tests, Sloth (TEL-DASH-08 to 14, 16, 20) |
| [queries.md](queries.md) | Storage ladder, reading Collector JSON with DuckDB, dedup, reruns, percentile provenance, short-process PromQL, LogQL and TraceQL recipes, goldens (TEL-QRY-01 to 11) |

## Shipped files

| Path | What it is |
|---|---|
| `generator/dashboard_specs.py` | The data spec an adopter edits: one function per dashboard. `build_all(namespace)` returns all nine |
| `generator/dashboard_emit.py` | Renders the spec to Classic JSON (default) or Perses (`--perses`). `--namespace`, `--out`, `--check` (exit 1 when a committed render differs). Runs under `python3 -I` |
| `dashboards/*.json` | The nine renders: `cli-usage`, `ci-pipeline`, `build`, `service-red`, `agent`, `batch`, `desktop`, `tests`, `library`. Generated, never hand-edited |
| `alerting/recording.rules.yml`, `alerting/alerts.rules.yml`, `alerting/tests.yml` | Recording rules, eight alerts, three `promtool test rules` cases |
| `slo/example-api.sloth.yml` | Two SLOs. Sloth generates the rules in CI; never commit them |
| `queries/` | The DuckDB views, thirteen recipes, golden outputs, the fixture generator and the GitHub jobs recipe (see `queries.md`) |

## checks/

Scripts the rule's Gate runs. Set `CHECKS=.claude/skills/telemetry-dashboards-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/telemetry-dashboards-reference/checks` when installed globally). Python scripts need Python 3.11 and the standard library, run as `python3 -I`, take `--help` (exit 0), exit 0 clean, 1 on findings and 2 on bad usage (a missing path or an empty directory included). The lints and `verify_dashboards.py` carry `--self-test` over `checks/fixtures/`; `gen_otlp.py` and the generator do not. A clean lint prints nothing.

| Script | Rules | Reads |
|---|---|---|
| `dashboard_lint.py` | TEL-DASH-02, 03, 04, 15, 17; the `rate-interval` row | dashboard JSON, files or directories |
| `burn_lint.py` | TEL-DASH-08, 09, 11 | `*.rules.yml` and `*.rules.yaml`, files or directories; no PyYAML needed |
| `verify_dashboards.py` | TEL-DASH-06 | a live Grafana: imports each dashboard and runs every panel and variable query |
| `run_recipes.py` | TEL-QRY-11 | the recipes in `queries/`, run with a given `duckdb` binary against the golden outputs |
| `pint.hcl`, `pint-online.hcl` | TEL-DASH-08, 11, 12 | pint policy, offline and against a live Prometheus |
| `fixtures/dashboards/`, `fixtures/alerts/` | the self-tests | one clean and several planted-violation files each. The seeded `neg2.rules.yml` is the TEL-DASH-12 negative |
| `fixtures/gen_otlp.py`, `fixtures/slo-stub.rules.yml` | TEL-DASH-06 | the generator writes synthetic OTLP metrics for the nine dashboards into a throwaway Prometheus; the rule file stands in for the two Sloth `slo:*` series of `service-red` |
| `fixtures/recipes/` | the `run_recipes.py` self-test | expected and actual pairs |

## Tool pins

Pinned 2026-12-04. Move a pin only with a re-run of the check that uses it.

| Tool | Version | Used by | In a package index as of 2026-12-04 |
|---|---|---|---|
| Grafana | 13.3.2 (2026-11-24) | TEL-DASH-01, 06 | no |
| Prometheus and promtool | 3.16.0 (2026-11-05) | TEL-DASH-12, 13 | no |
| pint | v0.90.0 (2026-11-11) | TEL-DASH-08, 11, 12 | no |
| Sloth | v0.16.0 (2026-04-04) | TEL-DASH-14 | no |
| DuckDB | 1.5.6 for the shipped recipes and goldens; another version means a one-time golden regeneration with the version in each header | TEL-QRY-11 | yes |
| `grafana-foundation-sdk` | 0.0.22, only if used | TEL-DASH-07 | no |

promtool, pint and Sloth were in no package index that could pin them as of 2026-12-04. A Gate step that needs one is listed under `did not run:` with the reason, never skipped silently. The shipped rule files were checked by `burn_lint.py` only (`alerts.md`, Dates and Versions).
