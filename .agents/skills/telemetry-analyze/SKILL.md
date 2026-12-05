---
name: telemetry-analyze
description: Procedure for turning exported telemetry into answers, covering the metric set per use case (CLI, CI pipeline, build, batch job, service, library, desktop app, AI agent, test run), queries over Collector JSON files with DuckDB or over Prometheus, Loki and Tempo, CI queue time, rerun and flake rates from the provider's jobs API, and Grafana dashboards, Prometheus alerts and Sloth SLOs as code with their lints and tests. Use when someone asks which telemetry metrics to track, for a dashboard or alert on CLI usage, CI health, build cache hit rate, batch job freshness or agent token spend, to query OTLP or JSONL telemetry files, to compute a p95, flake rate or rerun rate, or to set up burn-rate alerts or an SLO. Not for emitting telemetry (telemetry-instrument), reviewing existing dashboards (telemetry-review), finding why a Bazel build misses its cache (bazel-diagnose), or web, docs-site or campaign analytics (marketing-measurement, docs-instrument).
license: Apache-2.0
metadata:
  summary: Seven steps from the written question to a lint-clean dashboard, alert or recipe with golden output, and every number reported with its provenance
  keywords: telemetry,metrics,dashboards,grafana,prometheus,alerting,burn-rate,slo,sloth,duckdb,promql,logql,traceql,otlp-json,flake-rate,cache-hit,telemetry-analyze
  grim.requires.skills.telemetry-quality-reference: "./telemetry-quality-reference:0"
  grim.requires.skills.telemetry-dashboards-reference: "./telemetry-dashboards-reference:0"
---

# telemetry-analyze

Contents: [Stop condition](#stop-condition) · [Before you start](#before-you-start) ·
[1 Questions](#1-write-the-questions) · [2 Metric set](#2-pick-the-metric-set) ·
[3 Storage](#3-choose-the-storage-rung) · [4 Queries](#4-queries) ·
[5 Dashboards](#5-dashboards) · [6 Alerts](#6-alerts-and-slos) · [7 Report](#7-report) ·
[Ask the owner](#ask-the-owner) · [What agents get wrong](#what-agents-get-wrong-here) ·
[Dates and versions](#dates-and-versions) · [Siblings](#siblings)

The `telemetry-dashboards` rule loads when an agent edits a dashboard, an alert rule or a
telemetry query. This skill is the explicit trigger: decide what to measure, query exported
files, build a dashboard or an alert from nothing. It cites rule IDs and never restates a row.
It ships nothing: the generator, recipes, lints and templates are in the two reference skills.

## Stop condition

Stop when the recipes, lints and tests pass, or each one that did not run is listed under
`did not run:` with its reason. Stop and ask before any production alert threshold or SLO target:
never invent one.

## Before you start

- `QREF` is `.claude/skills/telemetry-quality-reference`, `DREF` is
  `.claude/skills/telemetry-dashboards-reference` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/` when installed globally).
  Neither path exists: the skills may sit elsewhere (a source checkout, another client's
  directory). Look for them first, point `QREF` and `DREF` at where they are, and say so in the
  report. Only when they are nowhere is the set not installed: say
  `grim add ghcr.io/ocx-sh/lore/telemetry-quality` and
  `grim add ghcr.io/ocx-sh/lore/telemetry-dashboards`, and stop.
- Set the adopter's paths, with these defaults when the project has none:
  `NS` (the project's Prometheus-form metric prefix; no default, read it from the project's own
  instruments, and ask the owner when there are none), `DASH_DIR=dashboards` (rendered
  dashboards), `RULES_DIR=alerting` (the directory of alert and recording rule files),
  `RULES_FILE=$RULES_DIR/alerts.rules.yml` (one rule file, the argument `promtool check rules`
  takes; the directory form is for `burn_lint` and `pint`), `DUCKDB=duckdb` (the binary on `PATH`;
  use a full path when the repository pins one), `GRAFANA_URL` (a throwaway Grafana; none means
  the live check is `did not run:`). A project with no rules yet creates `RULES_DIR` in step 6.
- `GEN` is the adopter's copy of `DREF/generator/` (step 5.1), for example `tools/dashboard-generator`.
  After the copy, never run the generator from `DREF`: `dashboard_emit.py` imports
  `dashboard_specs.py` from its own directory, so the installed one renders the unedited specs
  and ignores your edits, and `--check` and `dashboard_lint.py` pass either way.
- Shell state does not persist between calls. Repeat this block at the top of every call, with
  absolute paths, and run commands with `env -C <repo>` or absolute paths, never `cd`:

  ```sh
  export QREF=/abs/path/telemetry-quality-reference DREF=/abs/path/telemetry-dashboards-reference \
    GEN=/abs/repo/tools/dashboard-generator NS=<prefix> DASH_DIR=/abs/repo/dashboards \
    RULES_DIR=/abs/repo/alerting RULES_FILE=/abs/repo/alerting/alerts.rules.yml DUCKDB=duckdb
  ```

  Tree not writable (read-only checkout): render into a scratch directory, point `GEN`,
  `DASH_DIR` and `RULES_DIR` there, and say so in the report.
- Confirm the repository root is the tree under analysis (name it in the report). A stale
  directory of another repository, or one that is not writable, is not the tree: use the
  scratch-directory branch above and record the actual path in the report.
- No `NS` and no metric instruments in the project (a spans-only emitter): say so in the report
  and point to `telemetry-instrument`; render no dashboard and write no alert (steps 5 and 6 are
  `did not run: no metrics emitted`). Step 2 may still propose derived metrics from spans
  (`QREF/templates/collector/derive-metrics.yaml`) as an owner decision.
- The project emits nothing at all (no telemetry package, no meter, no spans, no records): this
  branch wins over the two below. Steps 5 and 6 are `did not run: no metrics emitted`, step 4
  runs against the shipped fixture only (a check of the recipes, never a finding), and step 2
  lists the use-case rows from `QREF/metric-sets.md` as a proposal, with `NS` marked
  `proposed, not emitted`. Point to `telemetry-instrument`.
- `NS` unknown and the question to the owner unanswered: run only the steps that need no `NS`
  (1, 2, 3, 4 and 7) and mark steps 5 and 6 `did not run: NS unknown`. Never render with a
  made-up `NS`: the lint passes and every panel points at a metric that does not exist.
- Tools: `python3` 3.11 or newer (standard library only). `duckdb`, `promtool`, `pint` and
  `sloth` are external binaries at the versions `DREF/SKILL.md` pins. Find each in this
  order: `PATH` (`command -v`), then the repository's toolchain or tool-lock bin directory
  (the shell-links bin directory the lock file names; `ls` it), then absent. Set `DUCKDB` to the
  full path found and run its version check: `"$DUCKDB" --version` must print `v1.5.6`;
  check `promtool --version`, `pint version` and `sloth version` against the pins in
  `DREF/SKILL.md` the same way. A wrong version is `did not run:` unless re-pinned
  deliberately. A binary found nowhere goes under `did not run:`. Never install one from the
  network during the run.
- DuckDB version: 1.5.6, the pin in `DREF/queries.md`. A repository on another version
  regenerates the goldens once as a deliberate re-pin; never regenerate them otherwise.
- Put a recipe, a dashboard spec and its rules under the directory layout the
  `telemetry-dashboards` rule loads by, or the rule will not load on your edit.

## 1. Write the questions

One line per question: what is asked, who acts on the answer, and what they do differently.
Keep the list in the report (step 7), as `question | owner | action`, and in the PR or issue
when there is one. A question nobody acts on is not measured (TEL-MET-01). An owner is a person or
team who acts on the answer; a `CODEOWNERS` entry is a candidate, written
`owner: <name> (from CODEOWNERS, confirm)`. No owner named in the
project: write `owner: unassigned (ask)` and put it under Open decisions. Done: each question
has a named owner and an action; an `unassigned` owner leaves step 1 not done, and the later
steps run as drafts.

## 2. Pick the metric set

Take the rows from `QREF/metric-sets.md` for the use case: CLI, CI pipeline, build, batch job,
service, library, desktop app, AI agent or test run. Write a new row first when none fits, with
its source, dimensions and the question it answers (TEL-MET-01). Put that row in the
project's own metric list or docs, never in the installed skill's `QREF/metric-sets.md`. A
project that emits spans only has no instruments to match against the rows: the row is the
metrics derived from its spans, or the report says no metrics exist and stops here for the
metric steps. Rules for the instrument itself:
one histogram per family, temporality, bucket sets, thresholds on boundaries (`QREF/metrics.md`,
TEL-MET). Never put an identifier or a free value on a dimension (TEL-SIG-03). The owner signs
off every threshold and SLO target. Done: every metric traces to a question from step 1.

## 3. Choose the storage rung

Use the ladder in `DREF/queries.md` (TEL-QRY-01). Default rung 1: the Collector file exporter
(`QREF/templates/collector/file-handoff.yaml`) plus DuckDB, which needs no backend. Move up a
rung only when a question needs live data, long retention or alerting. Done: the rung is named
with the reason in the report. Accepted reasons name a need: "no backend exists and the question
is answered once a week from files", "alerting is needed, so rung 3". Not accepted: "no backend"
alone, "Grafana is nicer".

## 4. Queries

1. Copy the nearest recipe from `DREF/queries/` and adapt it. Read Collector JSON with an
   explicit schema and `$.` paths, never auto-detect (TEL-QRY-02, TEL-QRY-03).
2. Deduplicate on `(trace_id, span_id)` before counting. Group reruns by the run id and the
   attempt of the CI run (TEL-QRY-05, TEL-QRY-06).
3. Run the recipes and keep the golden diff clean (TEL-QRY-11). The seed (42) is built into
   `queries/fixture/gen.py` and the clock into `run_recipes.py`; neither takes a flag:

   ```sh
   python3 -I "$DREF"/checks/run_recipes.py --duckdb "$DUCKDB" "$DREF"/queries
   ```

   `DUCKDB` is the binary at the pinned version. Absent, the script prints
   `did not run: duckdb absent` and exits 0; copy that line into the report. With no DuckDB
   there is no query rung: run the `gen.py` command below (no hand work), put its row counts
   under `Ran:`, skip the rest of step 4, and continue at step 5. "Stop" here means step 4
   only; steps 5 to 7 need no DuckDB. Step 4 is then done as: the recipes are
   `did not run: duckdb absent`, no percentile or other query number was produced, and the
   report says `Numbers: none produced`. Do not substitute `jq` or an ad-hoc script for a recipe: it has no golden output and
   its numbers are unverified. To analyse the project's own files with no DuckDB, name that as
   the blocker and ask the owner for one at the pinned version.

   ```sh
   SCRATCH=/abs/scratch-dir   # caller-supplied; mktemp -d would land in /tmp
   DATA=$(mktemp -d -p "$SCRATCH"); python3 -I "$DREF"/queries/fixture/gen.py --out "$DATA" --end-epoch 1796342400
   ```

   The `gen.py` output exists to be queried. Run one recipe against a data directory (the
   project's own Collector files, or `$DATA`) by loading the views, then the recipe:

   ```sh
   env -C "$DREF"/queries "$DUCKDB" -csv -init /dev/null -cmd "SET VARIABLE data_dir='$DATA';" \
     -cmd ".read views-json.sql" -c ".read q03-duration-percentiles.sql"
   ```

   Numbers from the shipped fixture are synthetic: they check the recipe and are never findings
   about the project. Report them only with the mark `synthetic fixture, not project data`.
4. Report every percentile with its provenance, exact or interpolated (TEL-QRY-07). `quantile_cont` over raw records is "exact"; "interpolated" means bucket-derived (`histogram_quantile`).
5. Short-lived producers: no bare instant selector, and promote resource attributes instead of
   joining `target_info` (TEL-QRY-08, TEL-QRY-09). The `otlp` DuckDB extension only under
   100 MB (TEL-QRY-04).
6. CI queue time, rerun and flake rates come from the provider's jobs API
   (`DREF/queries/ci-github-api.sql`, TEL-MET-07, TEL-MET-08), never from spans alone. Fetch
   each run attempt with `python3 -I "$DREF"/queries/fetch_jobs.py OWNER/REPO RUN_ID ATTEMPT OUT_DIR`
   (needs the `gh` CLI, a logged-in token and network). No token or no network: the queue,
   rerun and flake numbers are `did not run:`; never estimate them from spans. The recipe has
   only run on three synthetic rows, so say that beside any real figure.
7. A number you did not produce (read from a doc, a dashboard, the owner) is reported as
   quoted, with its source named and the mark `not reproduced`.

Done: each recipe has a fixture, a command, an engine version and a golden output.

## 5. Dashboards

1. Copy `DREF/generator/` into the adopter repo (that copy is `GEN`) and edit `GEN`'s
   `dashboard_specs.py`, not the installed skill. Never hand-edit a rendered JSON file
   (TEL-DASH-01). From here on run only `GEN`'s scripts.
2. Check every panel's metric against the project's own instruments (`NS` plus the metric
   name). The nine shipped boards (`cli-usage`, `ci-pipeline`, `build`, `batch`, `service-red`,
   `agent`, `desktop`, `tests`, `library`) are examples over `example_*` names. Drop each board whose use case does not
   apply, and rewrite or drop each panel whose metric the project does not emit. `--check` and
   `dashboard_lint.py` pass on a board over metrics that do not exist: they prove the render
   and the structure, never that the metric exists.
3. Render and check the committed output:

   ```sh
   python3 -I "$GEN"/dashboard_emit.py --namespace "$NS" --out "$DASH_DIR"
   python3 -I "$GEN"/dashboard_emit.py --namespace "$NS" --out "$DASH_DIR" --check
   python3 -I "$DREF"/checks/dashboard_lint.py "$DASH_DIR"
   ```

4. When a throwaway Grafana is available, run
   `python3 -I "$DREF"/checks/verify_dashboards.py --url "$GRAFANA_URL" "$DASH_DIR"` (TEL-DASH-06).
   A dashboard never run against a live Grafana is unverified: say so.
5. Route per `DREF/dashboards.md`. A use case with no shipped dashboard has its reason in
   `QREF/metric-sets.md`; do not invent a panel set for it.

Done: the lint is clean, the render matches the spec, and the live check ran or is named under
`did not run:`.

## 6. Alerts and SLOs

0. No alert or SLO asked for: step 6 is n/a, write `Alerts: n/a (not asked)` in the report and
   go to step 7. Thresholds
   and targets come from the owner, so with none given write no rule file; ask.
1. Recording rules, then alert rules with a volume guard and a staleness alert for batch jobs
   (`DREF/alerts.md`, TEL-DASH-08 to 13). Burn-rate alerts join two windows with `and` and carry
   no `for:`.
2. Every alert carries a `summary` and a `runbook_question`, and a severity.
3. Write the cases in `tests.yml`, including a low-traffic case and an early-ending series.
4. Sloth only for service SLOs (TEL-DASH-14): generate the rules in CI, never commit them:
   `sloth validate -i slo/` then `sloth generate -i slo/ -o rules/generated/`. `burn_lint` over
   `slo/` (the shipped `DREF/slo/`, or the project's own) exits 2 (`no rule files`): that is
   expected, it reads rule files only. The shipped `DREF/alerting/` files are for the `example` namespace: running `burn_lint` on them proves
   nothing about the project, so run every command on the project's own files.
5. Run, each against the files you changed:

   ```sh
   python3 -I "$DREF"/checks/burn_lint.py "$RULES_DIR"
   promtool check rules --lint=all --lint-fatal "$RULES_FILE"
   pint --offline --config "$DREF"/checks/pint.hcl lint "$RULES_DIR"
   promtool test rules "$RULES_DIR"/tests.yml
   ```

   pint also runs once on the seeded negative fixture
   `DREF/checks/fixtures/alerts/neg2.rules.yml`, which must fail (TEL-DASH-12). A pint that
   passes the negative is not checking. When `pint` is absent, run `burn_lint` on that negative
   instead and record `ran: burn_lint neg2.rules.yml -> exit 1 (expected)`, and list
   `did not run: pint on neg2.rules.yml: pint absent`. When `promtool` or `pint` is absent,
   `burn_lint` alone is not enough to call the alerts checked: report the rest as
   `did not run:` and say the rules are unverified beyond the burn-rate structure. A tool's
   `--self-test` proves the tool, not the project's files: run it when cheap, list it under
   `Ran:` as a self-test, and never count it as a check of the project.

Done: every rule file has a pass or a named `did not run:`.

## 7. Report

Every number carries its provenance: the query, the window, the engine and its version, exact or
interpolated. Every usage figure is labelled "opted-in cohort", never "users" (TEL-MET-10). A figure from
the shipped fixture is labelled `synthetic fixture, not project data` instead.
List `ran:` and `did not run:` with reasons. End with the owner decisions still open. Shape:

```text
Questions: question | owner | action
Rung: <rung> because <reason>
Ran: <command> -> <result>
Did not run: <command or step>: <reason>
Numbers: <value> | <query, window, engine version, exact or interpolated> (synthetic fixture, not project data, when it is) (or: none produced)
Alerts: <rule files and results> (or: n/a (not asked))
Open decisions: <thresholds, targets, retention, which boards>
```

## Ask the owner

- Alert thresholds, burn-rate windows and SLO targets for production.
- Retention and who may query the data (TEL-GOV-02 for usage telemetry).
- Which questions get a dashboard and which stay an ad-hoc recipe.

## What agents get wrong here

Cite the row; the fix is in the depth file.

- Invent an SLO target or a threshold and present it as a recommendation (TEL-DASH-08).
- Alert on a rate with no volume guard, or on a burn rate with `for:` stacked on two windows
  (TEL-DASH-08, TEL-DASH-09).
- Use a bare instant selector on a short-lived producer, or `target_info` joins (TEL-QRY-08,
  TEL-QRY-09).
- Count spans without deduplicating, or count a rerun as a new run (TEL-QRY-05, TEL-QRY-06).
- Hand-edit a rendered dashboard, or hard-code a datasource uid (TEL-DASH-01, TEL-DASH-02).
- A `histogram_quantile` over a sum that dropped `le` (TEL-DASH-04).
- Put the run id, the attempt or a trace id on a metric dimension to make a panel (TEL-CI-09,
  TEL-SIG-03).
- Report a usage average as "what users do" (TEL-MET-10).
- Ship a recipe with no golden output, or regenerate the golden with a different engine version
  (TEL-QRY-11).

## Dates and versions

Read 2026-12-04. Tool pins (Grafana, Prometheus and promtool, pint, Sloth, DuckDB) are in
`DREF/SKILL.md` with their read dates. DuckDB is 1.5.6 unless the repository re-pinned its goldens. This set installs none of promtool, pint or Sloth, and
their rows are verified separately; if you have none, say so.
Not studied: real backend pricing beyond the facts rows, profiles.

## Siblings

- `telemetry-instrument`: emit the signals this skill reads.
- `telemetry-review`: grade an existing dashboard or alert change.
- `telemetry-quality` rule: names, cardinality and units of what is measured.
- `marketing-measurement` and `docs-instrument`: web, docs-site and campaign analytics.
